"""A change to what gets packaged or linked installs the downloads before merge (spec 124 FR-017)."""

from pathlib import Path
import unittest

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github" / "workflows"


class ReleasePullRequestPathsTest(unittest.TestCase):
    def test_link_inputs_trigger_the_release_builds(self):
        for name in ("desktop-release.yml", "android-release.yml"):
            workflow = (WORKFLOWS / name).read_text()
            for path in (
                "src-tauri/Cargo.toml",
                ".cargo/**",
                "scripts/fetch-sherpa-onnx.ts",
                "scripts/lib/sherpaOnnx*.ts",
            ):
                self.assertIn(f"      - '{path}'\n", workflow, name)


if __name__ == "__main__":
    unittest.main()
