"""Combine independently uploaded results and check for a human approval.

The renderer has no API token. This final job only needs read access, never
writes reviews or checks, and never executes downloaded files.
"""
import json
import os
from pathlib import Path
import sys
from urllib.request import Request, urlopen

PROFILES = {"desktop": 280, "compact": 284, "xl": 289, "windows": 10}


def approved(reviews, author, head):
    # The reviews endpoint returns oldest first. Ordinary discussion does
    # not reverse a verdict. A dismissal or a later objection supersedes it.
    latest = {}
    for review in reviews:
        user = review.get("user") or {}
        reviewer = user.get("id")
        if not reviewer or reviewer == author or user.get("type") != "User":
            continue
        if review["state"] in {"APPROVED", "CHANGES_REQUESTED", "DISMISSED"}:
            latest[reviewer] = review
    return any(r["state"] == "APPROVED" and r.get("commit_id") == head and
               r.get("author_association") in {"OWNER", "MEMBER", "COLLABORATOR"}
               for r in latest.values())


def reviews(number):
    api = os.environ["GITHUB_API_URL"]
    repository = os.environ["GITHUB_REPOSITORY"]
    headers = {"Accept": "application/vnd.github+json",
               "Authorization": "Bearer " + os.environ["GITHUB_TOKEN"]}
    page = 1
    while True:
        url = f"{api}/repos/{repository}/pulls/{number}/reviews?per_page=100&page={page}"
        with urlopen(Request(url, headers=headers), timeout=30) as response:
            values = json.load(response)
        if not isinstance(values, list):
            raise ValueError("Invalid response from the reviews endpoint")
        yield from values
        if len(values) < 100:
            break
        page += 1


def validate(folder, revision, *, full, candidate=""):
    changed = []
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
        changed.extend(f"{profile}/{name}" for name in status["review"])
    return changed


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    pr = event.get("pull_request")
    revision = pr["base"]["sha"] if pr else os.environ["GITHUB_SHA"]
    changed = validate(Path(sys.argv[1]), revision, full=not pr, candidate=os.environ["GITHUB_SHA"])
    if not (pr and changed):
        print("All desktop checks completed.")
        return 0
    print(f"{len(changed)} scene or workflow changes to review.")
    if approved(reviews(pr["number"]), pr["user"]["id"], pr["head"]["sha"]):
        print("A repository reviewer approved this revision.")
        return 0
    message = ("Review the desktop artifacts for intentional visual and workflow changes. "
               "After a repository reviewer approves this PR at the current commit, "
               "re-run the failed Desktop review job.")
    print(message)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        print("## Desktop review requested\n\n" + message, file=summary)
    return 1


if __name__ == "__main__":
    sys.exit(main())
