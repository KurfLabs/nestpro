"""Verify local desktop results against the planned revisions and interactions."""
import json
import os
from pathlib import Path
import sys

PROFILES = {"desktop": 280, "compact": 284, "xl": 289, "windows": 10}


def validate(folder, revision, *, full, candidate=""):
    results = {}
    plan = json.loads((folder / "desktop-plan" / "plan.json").read_text(encoding="utf-8"))
    if plan["revision"] != revision or plan["candidate"] != candidate or plan["errors"]:
        raise ValueError("Invalid or stale desktop plan")
    for profile, count in PROFILES.items():
        path = folder / ("desktop-status-" + profile) / "status.json"
        status = json.loads(path.read_text(encoding="utf-8"))
        smoke = profile == "windows"
        minimum = count if full or smoke else 28
        planned = plan["jobs"][profile]
        tasks = plan["interactions"][profile]
        names = status["review"]
        counts = ("scenes", "frames", "comparisons", "ribbon", "form", "flows", "revealed",
                  "failed", "changed", "tradeoffs")
        if any(type(status[k]) is not int or status[k] < 0 for k in counts):
            raise ValueError(f"Invalid counts for {profile}")
        if (status["profile"] != profile or status["revision"] != revision or status["headless"]
                or status["candidate"] != candidate
                or status["failed"] or status["scenes"] < minimum
                or status["completed"] != planned or status["scenes"] != len(set(planned))
                or not isinstance(names, list) or len(names) != len(set(names))
                or not set(names).issubset(planned) or not 0 <= status["changed"] <= len(names)
                or status["tradeoffs"] and not names
                or status["interactions"] != tasks or not set(tasks).issubset(planned)
                or status["flows"] != sum(map(len, tasks.values()))
                or not smoke and not full and status["comparisons"] != len(planned)
                or status["frames"] != status["scenes"] or not status["revealed"]
                or not smoke and (status["full"] is not full or not status["ribbon"]
                                  or not status["form"] or not status["flows"])):
            raise ValueError(f"Failed, incomplete or stale results for {profile}")
        results[profile] = status
    return results


def summary(results):
    lines = ["## Desktop verification", "",
             "| Display | Screenshots | Keyboard paths | Interactions | Visual changes | Measurement changes |",
             "| --- | ---: | ---: | ---: | ---: | ---: |"]
    for profile, row in results.items():
        lines.append(f"| {profile} | {row['frames']} | {row['ribbon'] + row['form']} "
                     f"| {row['flows']} | {row['changed']} | {row['tradeoffs']} |")
    lines += ["", "All planned desktop checks passed. The `review-*` artifacts contain "
              "native screenshots, comparisons, input traces and reproduction commands."]
    return "\n".join(lines)


def main():
    # Verify every profile before reporting success. A stable visual difference
    # is useful evidence, even when all automated checks pass.
    results = validate(Path(sys.argv[1]), os.environ["REFERENCE"],
                       full=os.environ["GITHUB_EVENT_NAME"] != "pull_request",
                       candidate=os.environ["GITHUB_SHA"])
    message = summary(results)
    print(message)
    if path := os.getenv("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as output:
            print(message, file=output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
