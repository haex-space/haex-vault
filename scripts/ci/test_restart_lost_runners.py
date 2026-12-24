"""Tests for scripts/ci/restart_lost_runners.py and the workflow that calls it."""

from pathlib import Path
import re
import subprocess
import unittest
from unittest import mock

import restart_lost_runners as restart

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github" / "workflows"

# As GitHub wrote them on the runs of v3.2.3 and its pull requests, 2026-12-23 and 2026-12-24.
CAPACITY = ("notice", "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.")
NO_RUNNER = ("failure", "The job was not acquired by Runner of type hosted even after multiple attempts")
LOST = ("failure", "The hosted runner lost communication with the server. Anything in your workflow that terminates the runner process, starves it for CPU/Memory, or blocks its network access can cause this error.")
EXIT_CODE = ("failure", "Process completed with exit code 1.")
REPLACED = ("failure", "Canceling since a higher priority waiting request for ci-1551 exists")


def annotations(*entries: tuple[str, str]) -> list[dict]:
    return [{"annotation_level": level, "message": message} for level, message in entries]


def run(**changes) -> dict:
    return {
        "id": 1,
        "name": "Desktop release",
        "event": "pull_request",
        "status": "completed",
        "conclusion": "failure",
        "run_attempt": 1,
        "head_branch": "feat/x",
        "head_repository": {"full_name": "o/r"},
        "head_sha": "abc",
        "html_url": "https://example.invalid/1",
        **changes,
    }


class ReasonTest(unittest.TestCase):
    def test_githubs_own_words_name_the_reason(self):
        self.assertEqual(restart.lost_runner(annotations(CAPACITY, NO_RUNNER)), restart.NO_RUNNER)
        self.assertEqual(restart.lost_runner(annotations(LOST)), restart.RUNNER_LOST)

    def test_any_other_failure_is_none(self):
        for entries in ([EXIT_CODE], [REPLACED], [CAPACITY], [], [NO_RUNNER, EXIT_CODE]):
            self.assertIsNone(restart.lost_runner(annotations(*entries)), entries)


class FailedJobsTest(unittest.TestCase):
    def reasons(self, *jobs: tuple[str, str, tuple[str, str]]) -> list:
        """`failure_reasons` for jobs given as (name, conclusion, annotation)."""

        def api(path: str, _jq: str = ".") -> list:
            if path.startswith("check-runs/"):
                return annotations(jobs[int(path.split("/")[1])][2])
            return [{"id": i, "name": name, "conclusion": conclusion} for i, (name, conclusion, _) in enumerate(jobs)]

        with mock.patch.object(restart, "api", side_effect=api):
            return restart.failure_reasons(1)

    def test_a_job_that_only_adds_up_others_does_not_count(self):
        shard = ("End-to-end shard 1", "cancelled", NO_RUNNER)
        for prefix in ("", "CI / "):
            gates = [(f"{prefix}{name}", "failure", EXIT_CODE) for name in restart.SUMMARY_JOBS]
            self.assertEqual(self.reasons(*gates, shard), [restart.NO_RUNNER])
            self.assertEqual(self.reasons(*gates), [])

    def test_such_a_job_somebody_cancelled_counts(self):
        shard = ("End-to-end shard 1", "cancelled", NO_RUNNER)
        for name in ("Android", "CI / End-to-end suite"):
            self.assertIn(None, self.reasons(shard, (name, "cancelled", REPLACED)), name)

    def test_such_a_job_without_a_runner_counts(self):
        self.assertEqual(self.reasons(("Android", "cancelled", NO_RUNNER)), [restart.NO_RUNNER])

    def test_a_real_failure_beside_a_lost_runner_counts(self):
        shard = ("End-to-end shard 1", "cancelled", NO_RUNNER)
        for name in ("End-to-end shard 2", "End-to-end suite smoke", "Android build / Debug APK"):
            self.assertIn(None, self.reasons(shard, (name, "failure", EXIT_CODE)), name)


class DecisionTest(unittest.TestCase):
    def test_a_run_restarts_only_when_every_failed_job_lost_its_runner(self):
        self.assertTrue(restart.decide(1, [restart.NO_RUNNER, restart.RUNNER_LOST])[0])
        self.assertFalse(restart.decide(1, [restart.NO_RUNNER, None])[0])
        self.assertFalse(restart.decide(1, [])[0])

    def test_the_restarts_end(self):
        self.assertTrue(restart.decide(9, [restart.NO_RUNNER])[0])
        self.assertFalse(restart.decide(10, [restart.NO_RUNNER])[0])
        self.assertTrue(restart.decide(2, [restart.RUNNER_LOST])[0])
        self.assertFalse(restart.decide(3, [restart.NO_RUNNER, restart.RUNNER_LOST])[0])

    def test_a_commit_the_branch_left_behind_is_not_current(self):
        self.assertTrue(restart.is_current(run(), "abc"))
        self.assertFalse(restart.is_current(run(), "def"))
        self.assertFalse(restart.is_current(run(), None))
        self.assertTrue(restart.is_current(run(name="Release", event="push"), None))
        self.assertTrue(restart.is_current(run(event="workflow_dispatch"), "def"))


class HandleTest(unittest.TestCase):
    def posts(
        self, a_run: dict, reasons: list, head: str = "abc", dry_run: bool = False, code: int = 0, now: dict | None = None
    ) -> tuple[int, bool]:
        """How many restarts were sent, and what `handle` answered."""
        with (
            mock.patch.object(restart, "failure_reasons", return_value=reasons),
            mock.patch.object(restart, "branch_head", return_value=head),
            mock.patch.object(restart, "api", return_value=[now or a_run]),
            mock.patch.object(restart.subprocess, "run", return_value=mock.Mock(returncode=code, stderr="refused")) as sent,
            mock.patch.dict("os.environ", {"GITHUB_REPOSITORY": "o/r"}),
            mock.patch("builtins.print"),
        ):
            answer = restart.handle(a_run, dry_run)
        return sent.call_count, answer

    def test_only_a_qualifying_run_is_restarted(self):
        lost = [restart.NO_RUNNER]
        self.assertEqual(self.posts(run(), lost), (1, True))
        self.assertEqual(self.posts(run(), lost, dry_run=True), (0, True))
        self.assertEqual(self.posts(run(), lost, head="def"), (0, True))
        self.assertEqual(self.posts(run(), [None]), (0, True))
        self.assertEqual(self.posts(run(status="in_progress", conclusion=None), lost), (0, True))
        self.assertEqual(self.posts(run(conclusion="success"), lost), (0, True))
        self.assertEqual(self.posts(run(name="Dependabot auto-merge"), lost), (0, True))

    def test_a_refused_restart_is_reported(self):
        self.assertEqual(self.posts(run(), [restart.NO_RUNNER], code=1), (1, False))

    def test_a_run_somebody_else_restarted_is_no_error(self):
        for now in (run(run_attempt=2), run(status="queued", conclusion=None)):
            self.assertEqual(self.posts(run(), [restart.NO_RUNNER], code=1, now=now), (1, True))


    def test_the_branch_is_looked_up_in_the_repository_it_is_in(self):
        ref = {"ref": "refs/heads/feat/x", "object": {"sha": "abc"}}
        longer = {"ref": "refs/heads/feat/x2", "object": {"sha": "def"}}
        with mock.patch.object(restart, "api", return_value=[longer, ref]) as api:
            self.assertEqual(restart.branch_head(run(head_repository={"full_name": "fork/r"})), "abc")
            self.assertEqual(api.call_args.args[2], "fork/r")
            self.assertIsNone(restart.branch_head(run(head_repository=None)))

    def test_an_api_error_does_not_stop_the_next_runs(self):
        gone = subprocess.CalledProcessError(1, "gh", stderr="HTTP 404")
        with (
            mock.patch.object(restart, "recent_runs", return_value=[run(id=1), run(id=2)]),
            mock.patch.object(restart, "handle", side_effect=[gone, True]) as handle,
            mock.patch("builtins.print"),
        ):
            self.assertEqual(restart.main(["x", "recent"]), 1)
        self.assertEqual(handle.call_count, 2)


class WorkflowTest(unittest.TestCase):
    def test_the_workflow_covers_the_same_workflows_and_they_exist(self):
        text = (WORKFLOWS / "restart-lost-runners.yml").read_text(encoding="utf-8")
        block = re.search(r"    workflows:\n((?:      - .+\n)+)", text)
        self.assertEqual(tuple(re.findall(r"- (.+)", block[1])), restart.WORKFLOWS)
        names = {re.search(r"^name: (.+)$", p.read_text(encoding="utf-8"), re.M)[1] for p in WORKFLOWS.glob("*.yml")}
        self.assertLessEqual(set(restart.WORKFLOWS), names)

    def test_the_summary_jobs_are_those_ci_always_runs(self):
        text = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")
        jobs = re.split(r"^  (?=[\w-]+:$)", text, flags=re.M)
        always = {re.search(r"^    name: (.+)$", job, re.M)[1] for job in jobs if re.search(r"^    if: always\(\)$", job, re.M)}
        self.assertEqual(always, set(restart.SUMMARY_JOBS))

    def test_every_workflow_with_a_macos_job_is_covered(self):
        for path in WORKFLOWS.glob("*.yml"):
            text = path.read_text(encoding="utf-8")
            if re.search(r"^\s*(runs-on|- os|os|runner):.*macos", text, re.M):
                self.assertIn(re.search(r"^name: (.+)$", text, re.M)[1], restart.WORKFLOWS, path.name)


if __name__ == "__main__":
    unittest.main()
