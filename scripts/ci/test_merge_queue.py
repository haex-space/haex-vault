"""The CI runs the complete suite for the merge queue (issue #1336, CI-1).

A pull request in the queue is tested on GitHub's merge commit (`merge_group` event); that run must
run the full suite like the label `full-ci`, and every required check must report on it, or the
queue waits for a check that never comes. This test runs the `changes` job's script from ci.yml
with bash as a merge-group run.
"""

from pathlib import Path
import os
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"
CI = (WORKFLOWS / "ci.yml").read_text()

# The required status checks of branch protection on main.
REQUIRED = (
    "Documentation consistency",
    "Frontend build",
    "Rust checks (default)",
    "Rust checks (no-default)",
    "End-to-end suite",
)


def classify(event: str) -> dict[str, str]:
    script = re.search(r"- name: Detect what [^\n]*\n(?:.*\n)*?        run: \|\n((?:          .*\n|\n)+)", CI).group(1)
    with tempfile.NamedTemporaryFile("r") as output:
        env = {**os.environ, "GITHUB_EVENT_NAME": event, "GITHUB_OUTPUT": output.name, "BASE_SHA": "", "FULL_REQUESTED": "false"}
        subprocess.run(["bash", "-e", "-c", script], env=env, check=True, capture_output=True)
        return dict(line.split("=", 1) for line in output.read().split())


class MergeQueueTest(unittest.TestCase):
    def test_ci_runs_on_the_merge_queue(self):
        on = re.search(r"^on:\n(.*?)^\S", CI, re.S | re.M).group(1)
        self.assertRegex(on, r"(?m)^  merge_group:\n    types: \[checks_requested\]$")

    def test_a_merge_group_run_runs_the_full_suite(self):
        outputs = classify("merge_group")
        self.assertEqual(outputs.get("full"), "true")
        self.assertEqual(outputs.get("rust"), "true")

    def test_every_required_check_is_a_ci_job(self):
        names = {
            name.replace("${{ matrix.features }}", features)
            for name in re.findall(r"^    name: (.*)$", CI, re.M)
            for features in ("default", "no-default")
        }
        for name in REQUIRED:
            self.assertIn(name, names)

    def test_the_dependabot_merge_ignores_merge_group_runs(self):
        workflow = (WORKFLOWS / "dependabot-auto-merge.yml").read_text()
        self.assertIn("github.event.workflow_run.event == 'pull_request'", workflow)


if __name__ == "__main__":
    unittest.main()
