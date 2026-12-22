#!/usr/bin/env python3
"""Decide whether a Dependabot pull request may be merged (issue #1336, CI-5).

Usage: dependabot-merge-gate.py CHECK_RUNS WORKFLOW_RUNS, two files of JSON lines with the check
runs and the workflow runs of the pull request's head commit (`gh api --paginate
.../commits/<sha>/check-runs --jq '.check_runs[]'` and `.../actions/runs?head_sha=<sha>
--jq '.workflow_runs[]'`). Only the newest run of each workflow counts: a push or label event
cancels the run before it, and its cancelled checks stay on the commit.

Exits 0 only when every check that counts has finished as success, skipped or neutral, and the
complete suite ran: the end-to-end shards and the platform probes that only run in full mode
(label `full-ci` or a Dependabot author, see the `changes` job in ci.yml) must have passed, not
been skipped. Otherwise it prints what stands in the way and exits 1.
"""

import json
import sys

PASSING = {"success", "skipped", "neutral"}

# Jobs of ci.yml that run only in full mode. If one is missing or skipped, the run was a quick one.
FULL_SUITE = (
    "End-to-end suite shard (1/2)",
    "End-to-end suite shard (2/2)",
    "Android end-to-end (1/3)",
    "Android end-to-end (2/3)",
    "Android end-to-end (3/3)",
    "Platform probe (linux)",
    "Platform probe (android)",
)


def superseded_suites(workflow_runs: list[dict]) -> set[int]:
    """The check suites of workflow runs that a newer run of the same workflow replaced."""
    newest: dict[int, dict] = {}
    for run in workflow_runs:
        current = newest.get(run["workflow_id"])
        if current is None or run["run_number"] > current["run_number"]:
            newest[run["workflow_id"]] = run
    kept = {run["check_suite_id"] for run in newest.values()}
    return {run["check_suite_id"] for run in workflow_runs} - kept


def latest(check_runs: list[dict], workflow_runs: list[dict]) -> dict[tuple[str, str], dict]:
    """The newest run of every check, leaving out the checks of replaced workflow runs."""
    dropped = superseded_suites(workflow_runs)
    newest: dict[tuple[str, str], dict] = {}
    for run in check_runs:
        if (run.get("check_suite") or {}).get("id") in dropped:
            continue
        key = ((run.get("app") or {}).get("slug", ""), run["name"])
        if key not in newest or (run.get("started_at") or "") > (newest[key].get("started_at") or ""):
            newest[key] = run
    return newest


def problems(check_runs: list[dict], workflow_runs: list[dict]) -> list[str]:
    runs = latest(check_runs, workflow_runs)
    found: list[str] = []
    for (_, name), run in sorted(runs.items(), key=lambda item: item[0][1]):
        if run.get("status") != "completed":
            found.append(f"{name}: still {run.get('status')}")
        elif run.get("conclusion") not in PASSING:
            found.append(f"{name}: {run.get('conclusion')}")
    by_name = {name: run for (_, name), run in runs.items()}
    for name in FULL_SUITE:
        conclusion = by_name.get(name, {}).get("conclusion")
        if conclusion != "success":
            found.append(f"{name}: {conclusion or 'did not run'} (the complete suite must pass)")
    return found


def read_lines(path: str) -> list[dict]:
    with open(path) as lines:
        return [json.loads(line) for line in lines if line.strip()]


def main() -> int:
    check_runs, workflow_runs = read_lines(sys.argv[1]), read_lines(sys.argv[2])
    found = problems(check_runs, workflow_runs)
    if found:
        print("Not merging:", file=sys.stderr)
        for problem in found:
            print(f"- {problem}", file=sys.stderr)
        return 1
    print(f"All {len(latest(check_runs, workflow_runs))} checks passed, the complete suite included.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
