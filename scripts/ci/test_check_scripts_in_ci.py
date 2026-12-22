"""Every `check:*` script in package.json must run in a workflow (issue #1336, CI-3).

A check that no workflow runs protects nothing: four of them (61 node tests) stayed outside CI
unnoticed. This test fails when a new `check:*` script is added to package.json without a
`pnpm check:<name>` step in `.github/workflows/`.
"""

from pathlib import Path
import json
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]


def missing_checks(package_json: str, workflows: list[str]) -> list[str]:
    """The `check:*` scripts of package.json that no workflow runs."""
    names = [name for name in json.loads(package_json)["scripts"] if name.startswith("check:")]
    return [
        name
        for name in names
        if not any(re.search(rf"\bpnpm (run )?{re.escape(name)}(?![\w:-])", text) for text in workflows)
    ]


class CheckScriptsInCiTest(unittest.TestCase):
    def test_a_check_without_a_workflow_step_is_reported(self):
        package_json = json.dumps(
            {"scripts": {"check:a": "x", "check:a-b": "x", "check:c": "x", "lint": "x"}}
        )
        workflow = "run: corepack pnpm check:a-b\nrun: pnpm run check:c\n"
        self.assertEqual(missing_checks(package_json, [workflow]), ["check:a"])

    def test_every_check_script_runs_in_a_workflow(self):
        workflows = [path.read_text() for path in sorted((ROOT / ".github" / "workflows").glob("*.y*ml"))]
        self.assertEqual(missing_checks((ROOT / "package.json").read_text(), workflows), [])


if __name__ == "__main__":
    unittest.main()
