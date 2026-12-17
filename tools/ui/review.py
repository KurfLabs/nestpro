"""Combine independently uploaded results and check for a human approval.

The renderer has no API token. This final job only needs read access, never
writes reviews or checks, and never executes downloaded files.
"""
import json
import os
from pathlib import Path
import re
import sys
from urllib.request import Request, urlopen

PROFILES = {"desktop": 280, "compact": 284, "xl": 289, "windows": 10}


def latest_verdicts(reviews, author):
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
    return latest.values()


def approved(reviews, author, head):
    return any(r["state"] == "APPROVED" and r.get("commit_id") == head and
               r.get("author_association") in {"OWNER", "MEMBER", "COLLABORATOR"}
               for r in latest_verdicts(reviews, author))


def github_items(endpoint):
    api = os.environ["GITHUB_API_URL"]
    repository = os.environ["GITHUB_REPOSITORY"]
    headers = {"Accept": "application/vnd.github+json",
               "Authorization": "Bearer " + os.environ["GITHUB_TOKEN"]}
    page = 1
    while True:
        url = f"{api}/repos/{repository}/{endpoint}?per_page=100&page={page}"
        with urlopen(Request(url, headers=headers), timeout=30) as response:
            values = json.load(response)
        if not isinstance(values, list) or not all(isinstance(v, dict) for v in values):
            raise ValueError(f"Invalid response from {endpoint}")
        yield from values
        if len(values) < 100:
            break
        page += 1


def reviews(number):
    return github_items(f"pulls/{number}/reviews")


def solo_maintainer(pr, history):
    """Only the sole human collaborator, on a branch in their own repository."""
    author = pr["user"]
    repo = (pr["base"].get("repo") or {}).get("id")
    if (not repo or (pr["head"].get("repo") or {}).get("id") != repo
            or author.get("type") != "User" or not author.get("id")
            or not re.fullmatch(r"[0-9a-f]{40}", pr["head"]["sha"])):
        return False
    if any(r["state"] == "CHANGES_REQUESTED" for r in latest_verdicts(history, author["id"])):
        return False
    # The default affiliation includes inherited access. Only known bots
    # can be skipped. A missing or incomplete response cannot grant access.
    people = [c for c in github_items("collaborators") if c.get("type") != "Bot"]
    return (len(people) == 1 and people[0].get("type") == "User"
            and people[0].get("id") == author["id"]
            and people[0].get("permissions", {}).get("admin") is True)


def signoff_command(pr):
    return f"/desktop-signoff {pr['head']['sha']}"


def signoff_comment(pr):
    """Read the PR conversation in ascending ID order, including withdrawals."""
    signed = None
    for comment in github_items(f"issues/{pr['number']}/comments"):
        user = comment.get("user") or {}
        if (user.get("id") != pr["user"]["id"] or user.get("type") != "User"
                or comment.get("performed_via_github_app") is not None):
            continue
        body = (comment.get("body") or "").strip()
        if body == signoff_command(pr):
            signed = comment["id"]
        elif body == f"/desktop-revoke {pr['head']['sha']}":
            signed = None
    return signed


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
    history = list(reviews(pr["number"]))
    if approved(history, pr["user"]["id"], pr["head"]["sha"]):
        print("A repository reviewer approved this revision.")
        return 0
    comment = None
    if solo_maintainer(pr, history):
        comment = signoff_comment(pr)
        if comment:
            message = (f"The sole maintainer signed off on {pr['head']['sha']} "
                       f"in PR comment {comment}.")
        else:
            message = ("Review the desktop artifacts. To accept the visual and workflow changes "
                       "as the sole maintainer, post this line by itself in a new PR comment "
                       "and re-run the failed Desktop review job.\n\n"
                       f"`{signoff_command(pr)}`")
    else:
        message = ("Review the desktop artifacts for intentional visual and workflow changes. "
                   "After a repository reviewer approves this PR at the current commit, "
                   "re-run the failed Desktop review job.")
    heading = "Desktop sign-off" if comment else "Desktop review requested"
    print(message)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        print(f"## {heading}\n\n{message}", file=summary)
    return 0 if comment else 1


if __name__ == "__main__":
    sys.exit(main())
