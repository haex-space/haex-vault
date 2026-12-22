"""Tests for scripts/ci/dependabot-merge-gate.py and the workflow that calls it (issue #1336, CI-5)."""

from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
_spec = spec_from_file_location("dependabot_merge_gate", Path(__file__).with_name("dependabot-merge-gate.py"))
gate = module_from_spec(_spec)
_spec.loader.exec_module(gate)


CI, OLD_CI = 2, 1  # check suites of the newest and of a cancelled earlier CI run
WORKFLOW_RUNS = [
    {"workflow_id": 7, "run_number": 11, "check_suite_id": OLD_CI, "status": "in_progress"},
    {"workflow_id": 7, "run_number": 12, "check_suite_id": CI, "status": "completed"},
]


def run(name: str, conclusion: str | None = "success", started: str = "2026-12-19T10:00:00Z", app: str = "github-actions", suite: int = CI):
    status = "completed" if conclusion else "in_progress"
    return {
        "name": name,
        "status": status,
        "conclusion": conclusion,
        "started_at": started,
        "app": {"slug": app},
        "check_suite": {"id": suite},
    }


def problems(check_runs: list[dict]) -> list[str]:
    return gate.problems(check_runs, WORKFLOW_RUNS)


def full_run(*extra: dict) -> list[dict]:
    return [run(name) for name in gate.FULL_SUITE] + [run("Rust checks (default)"), *extra]


class MergeGateTest(unittest.TestCase):
    def test_a_complete_green_run_may_merge(self):
        self.assertEqual(problems(full_run(run("Platform probe (macos, files)", "skipped"))), [])

    def test_a_failed_or_cancelled_check_blocks(self):
        found = problems(full_run(run("Android", "failure"), run("CodeRabbit", "cancelled", app="coderabbitai")))
        self.assertEqual(found, ["Android: failure", "CodeRabbit: cancelled"])

    def test_a_running_check_blocks(self):
        self.assertEqual(problems(full_run(run("CodeRabbit", None, app="coderabbitai"))), ["CodeRabbit: still in_progress"])

    def test_a_quick_run_without_the_heavy_suites_blocks(self):
        quick = [run(name, "skipped") if name.startswith("Android end") else run(name) for name in gate.FULL_SUITE]
        found = problems(quick[1:])
        self.assertIn("End-to-end suite shard (1/2): did not run (the complete suite must pass)", found)
        self.assertIn("Android end-to-end (1/3): skipped (the complete suite must pass)", found)

    def test_only_the_newest_run_of_a_check_counts(self):
        older = run("Classify changes", "cancelled", started="2026-12-19T09:00:00Z")
        self.assertEqual(problems(full_run(older, run("Classify changes"))), [])
        newer_failure = run("Classify changes", "failure", started="2026-12-19T11:00:00Z")
        self.assertEqual(problems(full_run(run("Classify changes"), newer_failure)), ["Classify changes: failure"])

    def test_a_run_that_is_only_waiting_for_another_workflow_waits(self):
        probe = run("Platform probe (android)", None)
        checks = [run(name) for name in gate.FULL_SUITE if name != probe["name"]] + [probe]
        self.assertEqual(gate.verdict(checks, WORKFLOW_RUNS), "wait")
        self.assertEqual(gate.verdict(full_run(), WORKFLOW_RUNS), "merge")
        self.assertEqual(gate.verdict(full_run(probe, run("Android", "failure")), WORKFLOW_RUNS), "refuse")

    def test_green_checks_do_not_merge_while_a_companion_workflow_is_running(self):
        probes = {"workflow_id": 8, "run_number": 3, "check_suite_id": 3, "status": "in_progress"}
        checks = full_run()
        self.assertEqual(gate.verdict(checks, [*WORKFLOW_RUNS, probes]), "wait")

    def test_a_workflow_that_has_not_started_its_probes_yet_waits(self):
        checks = [run(name) for name in gate.FULL_SUITE if not name.startswith("Platform probe")]
        probes = {"workflow_id": 8, "run_number": 3, "check_suite_id": 3, "status": "in_progress"}
        self.assertEqual(gate.verdict(checks, [*WORKFLOW_RUNS, probes]), "wait")
        self.assertEqual(gate.verdict(checks, WORKFLOW_RUNS), "refuse")

    def test_the_checks_of_a_replaced_workflow_run_do_not_count(self):
        cancelled = run("Android clippy (${{ matrix.features }})", "cancelled", suite=OLD_CI)
        self.assertEqual(problems(full_run(cancelled)), [])
        other_app = run("CodeRabbit", "failure", app="coderabbitai", suite=99)
        self.assertEqual(problems(full_run(other_app)), ["CodeRabbit: failure"])


class WorkflowTest(unittest.TestCase):
    def test_ci_runs_the_complete_suite_for_dependabot(self):
        workflow = (ROOT / ".github" / "workflows" / "ci.yml").read_text()
        self.assertRegex(workflow, r"FULL_REQUESTED: \$\{\{[^}]*github\.event\.pull_request\.user\.login == 'dependabot\[bot\]'")

    def test_the_merge_workflow_merges_with_a_merge_commit_after_the_gate(self):
        workflow = (ROOT / ".github" / "workflows" / "dependabot-auto-merge.yml").read_text()
        self.assertIn("workflow_run:", workflow)
        self.assertIn("scripts/ci/dependabot-merge-gate.py", workflow)
        merges = re.findall(r"run: gh pr merge[^\n]*", workflow)
        self.assertEqual(len(merges), 1, merges)
        self.assertIn("--merge", merges[0])
        self.assertIn("--match-head-commit", merges[0])
        self.assertNotIn("--rebase", merges[0])
        self.assertNotIn("--auto", merges[0])
        top = workflow.split("\njobs:", 1)[0]
        self.assertNotIn("write", top, "write permissions belong to the job, not the workflow")


if __name__ == "__main__":
    unittest.main()
