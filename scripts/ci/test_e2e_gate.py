"""The required check "End-to-end suite" must not pass with nothing run (issue #1336, CI-1).

A pull request that changes code and lacks the label `full-ci` runs the smoke scenarios; the gate
job then requires them. This test runs the gate's script from ci.yml with bash, and checks that
every scenario of the smoke list exists.
"""

from pathlib import Path
import os
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]
CI = (ROOT / ".github" / "workflows" / "ci.yml").read_text()


def gate_script() -> str:
    match = re.search(
        r"(?ms)^      - name: Require the end-to-end run to pass\n"
        r"(?:(?!^      - name:|^  [\w-]+:).*(?:\n|$))*?"
        r"^        run: \|\n((?:(?:          .*|)\n)+)",
        CI,
    )
    if not match:
        raise AssertionError("ci.yml: the step of the gate job `e2e` was not found")
    return match.group(1)


def gate(changes="success", full="false", rust="true", shards="skipped", smoke="skipped") -> bool:
    env = {**os.environ, "CHANGES": changes, "FULL": full, "RUST": rust, "SHARDS_RESULT": shards, "SMOKE_RESULT": smoke}
    result = subprocess.run(["bash", "-e", "-c", gate_script()], env=env, capture_output=True, text=True)
    return result.returncode == 0


class EndToEndGateTest(unittest.TestCase):
    def test_a_code_pull_request_needs_the_smoke_run(self):
        self.assertTrue(gate(smoke="success"))
        self.assertFalse(gate(smoke="skipped"))
        self.assertFalse(gate(smoke="failure"))

    def test_the_full_suite_needs_every_shard(self):
        self.assertTrue(gate(full="true", shards="success"))
        self.assertFalse(gate(full="true", shards="skipped", smoke="success"))
        self.assertFalse(gate(full="true", shards="failure"))

    def test_a_pull_request_without_code_runs_no_scenario(self):
        self.assertTrue(gate(rust="false"))

    def test_a_failed_classification_fails(self):
        self.assertFalse(gate(changes="failure", full="", rust=""))

    def test_every_smoke_scenario_exists(self):
        job = re.search(r"^  e2e-smoke:\n((?:    .*\n|\n)+)", CI, re.M).group(1)
        names = re.findall(r"--scenario ([\w-]+)", job)
        self.assertGreaterEqual(len(names), 5)
        for name in names:
            path = ROOT / "scripts" / "e2e" / "scenarios" / f"{name}.test.ts"
            self.assertTrue(path.is_file(), name)
            source = path.read_text()
            self.assertRegex(
                source,
                rf"\bscenario\(\s*['\"]{re.escape(name)}['\"]",
                f"{path} must declare the smoke scenario {name}",
            )


if __name__ == "__main__":
    unittest.main()
