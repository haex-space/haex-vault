"""The `changes` job of ci.yml must not call a file the Rust tests read documentation (issue #1336, CI-2).

A pull request that only touches `.github/`, `docs/`, `specs/`, `.spaex/` or Markdown skips the
Rust checks. Some Rust tests read spec files (contracts, analysis sets), so a change to one of them
must run the Rust checks, or a broken contract reaches main green. This test runs the classifier
loop from ci.yml with bash and checks it against every spec path the Rust sources name.
"""

from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]


def rust_loop() -> str:
    """The loop of the `changes` job that sets `rust`, reading paths from stdin."""
    workflow = (ROOT / ".github" / "workflows" / "ci.yml").read_text()
    match = re.search(
        r"^          rust=false\n(.*?^          done <<< \"\$changed_paths\")\n",
        workflow,
        re.S | re.M,
    )
    if not match:
        raise AssertionError("ci.yml: the loop that sets `rust` was not found")
    return match.group(1)


def runs_rust(paths: list[str]) -> bool:
    script = f'changed_paths=$(cat)\nrust=false\n{rust_loop()}\necho "$rust"\n'
    result = subprocess.run(
        ["bash", "-c", script], input="\n".join(paths) + "\n", capture_output=True, text=True, check=True
    )
    return result.stdout.strip() == "true"


def spec_paths_read_by_rust() -> list[str]:
    """One file for every `specs/...` path a Rust source names (a directory stands for its files)."""
    named: set[str] = set()
    for source in (ROOT / "src-tauri").rglob("*.rs"):
        if "target" in source.relative_to(ROOT).parts:
            continue
        # String literals only (`.join("../specs/...")`); a doc comment's link reads nothing.
        named.update(re.findall(r'"/?\.\./(specs/[^"]+)"', source.read_text(errors="replace")))
    files: list[str] = []
    for name in sorted(named):
        path = ROOT / name
        if path.is_dir():
            files.extend(str(f.relative_to(ROOT)) for f in sorted(path.rglob("*")) if f.is_file())
        else:
            files.append(name)
    return files


class RustChangeClassesTest(unittest.TestCase):
    def test_documentation_alone_skips_rust(self):
        for path in ("README.md", "docs/a.md", "specs/017-extension-host/spec.md", ".github/workflows/x.yml"):
            self.assertFalse(runs_rust([path]), path)

    def test_code_runs_rust(self):
        self.assertTrue(runs_rust(["docs/a.md", "src-tauri/src/lib.rs"]))

    def test_every_spec_file_a_rust_test_reads_runs_rust(self):
        paths = spec_paths_read_by_rust()
        self.assertTrue(paths, "no spec path found in src-tauri; the pattern is out of date")
        self.assertEqual([path for path in paths if not runs_rust([path])], [])


if __name__ == "__main__":
    unittest.main()
