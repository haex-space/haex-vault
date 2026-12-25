#!/usr/bin/env python3
"""Restart workflow runs that failed only because GitHub had no runner or lost one.

    python3 scripts/ci/restart_lost_runners.py run <run id> [--dry-run]
    python3 scripts/ci/restart_lost_runners.py recent [--dry-run]

`recent` looks at the runs that ended in the last hours. Called by
`.github/workflows/restart-lost-runners.yml`, with `gh` and `GITHUB_REPOSITORY`.

macOS runners are scarce: GitHub cancels a job that got none, and the run stays red until somebody
presses "Re-run failed jobs" (four times for v3.2.3). A run is restarted only when **every** failed job
says so in GitHub's own words. A test that failed, a job somebody cancelled and a run replaced by a newer
push are left alone, and so is a run whose branch has moved on.
"""

from __future__ import annotations

from datetime import datetime, timedelta, timezone
import json
import os
import subprocess
import sys
from urllib.parse import quote

# The workflows the restart covers; restart-lost-runners.yml has to name the same ones (tested).
WORKFLOWS = (
    "Android release",
    "CI",
    "Desktop release",
    "Install tests",
    "Model suites",
    "Platform probes",
    "Release",
    "llama.cpp platforms",
)
# CI's jobs that only add up the results of others (`if: always()`). They fail with an exit code of their
# own whenever one of those lost its runner, and a restart runs them again.
SUMMARY_JOBS = ("Android", "End-to-end suite")
FAILED = {"failure", "cancelled", "timed_out", "startup_failure"}

# GitHub's annotation on a job without a runner, or whose runner vanished, and the last attempt that is
# still restarted. A runner also vanishes when a job uses up its memory, which a restart does not cure, so
# that one gets few tries.
NO_RUNNER = "The job was not acquired by Runner of type hosted"
RUNNER_LOST = "The hosted runner lost communication with the server"
LAST_ATTEMPT = {NO_RUNNER: 10, RUNNER_LOST: 3}

RECENT = timedelta(hours=6)
# How long ago a run may have started: a release takes hours, and its restarts keep the first date.
STARTED = timedelta(days=3)


def lost_runner(annotations: list[dict]) -> str | None:
    """Which of the two messages the failed job carries, None for any other failure."""
    failures = [a["message"] or "" for a in annotations if a["annotation_level"] == "failure"]
    for reason in LAST_ATTEMPT:
        if failures and all(message.startswith(reason) for message in failures):
            return reason
    return None


def decide(attempt: int, reasons: list[str | None]) -> tuple[bool, str]:
    """Whether a run is restarted, from what stopped each of its failed jobs."""
    if not reasons:
        return False, "no failed job"
    if None in reasons:
        return False, "a job failed for another reason"
    for reason in reasons:
        if attempt >= LAST_ATTEMPT[reason]:
            return False, f"attempt {attempt} is the last one for: {reason}"
    return True, f"{len(reasons)} job(s) without a runner or with a lost one"


def is_current(run: dict, branch_head: str | None) -> bool:
    """False for a run of a commit the branch has left behind: nobody waits for its result."""
    if run["name"] == "Release" or run["event"] == "workflow_dispatch":
        return True  # A tag does not move; a run started by hand is wanted as it is.
    return branch_head == run["head_sha"]


def api(path: str, jq: str = ".", repository: str | None = None) -> list:
    """The answer of a GET request, one entry per line `jq` prints, over all pages."""
    repository = repository or os.environ["GITHUB_REPOSITORY"]
    command = ["gh", "api", "--paginate", f"repos/{repository}/{path}", "--jq", f"{jq} | @json"]
    output = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    return [json.loads(line) for line in output.splitlines()]


def branch_head(run: dict) -> str | None:
    """The newest commit of the run's branch, which for a pull request from a fork is in the fork."""
    if not run["head_repository"]:
        return None  # The fork was deleted.
    branch = run["head_branch"]
    # `matching-refs` answers an unknown branch with an empty list, not with an error.
    refs = api(f"git/matching-refs/heads/{quote(branch)}", ".[]", run["head_repository"]["full_name"])
    return next((ref["object"]["sha"] for ref in refs if ref["ref"] == f"refs/heads/{branch}"), None)


def is_summary(job_name: str) -> bool:
    """Whether the job only adds up others; a workflow that calls CI puts "<its job> / " before the name."""
    return job_name.rsplit(" / ", 1)[-1] in SUMMARY_JOBS


def failure_reasons(run_id: int) -> list[str | None]:
    """What stopped each failed job; ends at the first one that failed for another reason."""
    reasons: list[str | None] = []
    for job in api(f"actions/runs/{run_id}/jobs?per_page=100", ".jobs[]"):
        if job["conclusion"] in FAILED:
            reason = lost_runner(api(f"check-runs/{job['id']}/annotations", ".[]"))
            # A summary job somebody cancelled says that nobody wants the run.
            if reason is None and is_summary(job["name"]) and job["conclusion"] == "failure":
                continue
            reasons.append(reason)
            if reason is None:
                break
    return reasons


def handle(run: dict, dry_run: bool) -> bool:
    """Restarts the run if it qualifies; False when GitHub refused the restart."""
    label = f"{run['name']} {run['html_url']} (attempt {run['run_attempt']})"
    if run["status"] != "completed" or run["conclusion"] not in FAILED or run["name"] not in WORKFLOWS:
        print(f"leave   {label}: {run['status']}, {run['conclusion']}")
        return True
    restart, why = decide(run["run_attempt"], failure_reasons(run["id"]))
    if restart and not is_current(run, branch_head(run)):
        restart, why = False, "its branch has a newer commit or is gone"
    print(f"{'restart' if restart else 'leave  '} {label}: {why}")
    if not restart or dry_run:
        return True
    path = f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/runs/{run['id']}/rerun-failed-jobs"
    result = subprocess.run(["gh", "api", "-X", "POST", path], capture_output=True, text=True)
    if result.returncode == 0:
        return True
    # The schedule, the end of the run and a person can all restart it at the same time.
    now = api(f"actions/runs/{run['id']}")[0]
    if now["run_attempt"] > run["run_attempt"] or now["status"] != "completed":
        print(f"leave   {label}: somebody else restarted it")
        return True
    print(f"::error::could not restart {label}: {result.stderr.strip()}")
    return False


def handle_safely(run: dict, dry_run: bool) -> bool:
    """`handle`, but an API error (the run was deleted, GitHub is down) does not keep the next runs waiting."""
    try:
        return handle(run, dry_run)
    except subprocess.CalledProcessError as error:
        print(f"::error::could not look at {run['name']} {run['html_url']}: {(error.stderr or '').strip()}")
        return False


def recent_runs(now: datetime) -> list[dict]:
    since = (now - STARTED).strftime("%Y-%m-%dT%H:%M:%SZ")
    ended = (now - RECENT).strftime("%Y-%m-%dT%H:%M:%SZ")
    runs = [
        run
        for conclusion in ("failure", "cancelled")
        for run in api(f"actions/runs?per_page=100&status={conclusion}&created=%3E%3D{since}", ".workflow_runs[]")
    ]
    return [run for run in runs if run["name"] in WORKFLOWS and run["updated_at"] >= ended]


def main(argv: list[str]) -> int:
    dry_run = "--dry-run" in argv
    args = [arg for arg in argv[1:] if arg != "--dry-run"]
    if len(args) == 2 and args[0] == "run" and args[1].isdigit():
        runs = api(f"actions/runs/{args[1]}")
    elif args == ["recent"]:
        runs = recent_runs(datetime.now(timezone.utc))
    else:
        print(__doc__, file=sys.stderr)
        return 2
    results = [handle_safely(run, dry_run) for run in runs]
    print(f"{len(runs)} run(s) looked at")
    return 0 if all(results) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
