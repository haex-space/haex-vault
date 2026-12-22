"""Every file the 500-line baseline accepts states why it is large and where it would split.

The constitution's 500-LoC rule: a file clearly over 500 lines MUST be split or carry an explicit,
documented reason to remain large together with a concrete plan for a later split (issue #1336,
RULE-3). `.code-checks.json` lists the accepted files under `baseline.max-lines`; each of them needs
the header `Maintainability exception (spaex 500-LoC rule): <reason> ... split plan: <plan>` near its
top, so the reason travels with the file and a reader meets it before the code.
"""

from pathlib import Path
import json
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
HEADER_LINES = 40


def missing_reasons(baseline: dict[str, int], read) -> list[str]:
    """The baselined files whose first lines lack the exception and its split plan."""
    missing = []
    for path in sorted(baseline):
        head = "\n".join(read(path).splitlines()[:HEADER_LINES])
        has_reason = "Maintainability exception (spaex 500-LoC rule):" in head
        has_plan = re.search(r"split plan", head, re.IGNORECASE) is not None
        if not (has_reason and has_plan):
            missing.append(path)
    return missing


class MaxLinesReasonsTest(unittest.TestCase):
    def test_a_file_without_reason_or_plan_is_reported(self):
        files = {
            "a.ts": "// Maintainability exception (spaex 500-LoC rule): one table.\n// Split plan: by area.\n",
            "b.ts": "// Maintainability exception (spaex 500-LoC rule): one table.\n",
            "c.ts": "// A file.\n",
        }
        self.assertEqual(missing_reasons({name: 600 for name in files}, files.__getitem__), ["b.ts", "c.ts"])

    def test_every_baselined_file_states_its_reason_and_split_plan(self):
        baseline = json.loads((ROOT / ".code-checks.json").read_text())["baseline"].get("max-lines", {})
        self.assertEqual(missing_reasons(baseline, lambda path: (ROOT / path).read_text()), [])


if __name__ == "__main__":
    unittest.main()
