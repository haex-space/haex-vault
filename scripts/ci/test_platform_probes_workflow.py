"""The platform probes run in a workflow of their own (issue #1336, CI-1).

A missing macOS runner or a network failure in a probe must not turn the CI run red, so the probes
live in `platform-probes.yml`. They still run when the CI runs its complete suite (main, `full-ci`,
merge queue, Dependabot, release), and the Dependabot merge still waits for them.
"""

from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"


def read(name: str) -> str:
    return (WORKFLOWS / name).read_text()


def triggers(workflow: str) -> list[str]:
    """The event names of the top-level `on:` block."""
    block = re.search(r"^on:\n(.*?)^\S", workflow, re.S | re.M)
    if not block:
        raise AssertionError("no top-level `on:` block")
    return re.findall(r"^  ([a-z_]+):", block.group(1), re.M)


def probes_exercise(path: str) -> bool:
    """The path filter of the `changes` job, run with bash for one changed path."""
    loop = re.search(
        r'^          platform=false\n.*?^          done <<< "\$changed_paths"\n',
        read("platform-probes.yml"),
        re.S | re.M,
    ).group(0)
    script = f'changed_paths=$1\n{loop}echo "$platform"\n'
    result = subprocess.run(["bash", "-c", script, "-", path], capture_output=True, text=True, check=True)
    return result.stdout.strip() == "true"


class PlatformProbesWorkflowTest(unittest.TestCase):
    def test_a_changed_build_input_runs_the_windows_and_macos_probes(self):
        for path in (".cargo/config.toml", "src-tauri/Cargo.toml", "scripts/lib/sherpaOnnxDownload.ts"):
            self.assertTrue(probes_exercise(path), path)
        self.assertFalse(probes_exercise("README.md"))

    def test_the_android_probe_restores_the_emulator_the_ci_saves(self):
        key = re.compile(r"key: (avd-\S+)")
        saved = set(key.findall(read("ci.yml")))
        self.assertEqual(set(key.findall(read("platform-probes.yml"))) - saved, set())

    def test_ci_runs_no_platform_probe(self):
        self.assertNotIn("Platform probe", read("ci.yml"))

    def test_the_probes_run_on_every_event_the_ci_runs_on(self):
        probes = triggers(read("platform-probes.yml"))
        for event in triggers(read("ci.yml")):
            self.assertIn(event, probes)
        self.assertIn("merge_group", probes)

    def test_the_probes_run_in_full_mode_like_the_ci(self):
        full = re.compile(r"FULL_REQUESTED: (\$\{\{.*\}\})")
        self.assertEqual(full.search(read("platform-probes.yml")).group(1), full.search(read("ci.yml")).group(1))

    def test_the_probes_the_dependabot_gate_requires_are_in_the_workflow(self):
        workflow = read("platform-probes.yml")
        for name in ("Platform probe (linux)", "Platform probe (android)"):
            self.assertIn(f"name: {name}\n", workflow)

    def test_the_dependabot_merge_also_starts_when_the_probes_finish(self):
        workflows = re.search(r"workflows: \[(.*)\]", read("dependabot-auto-merge.yml")).group(1)
        self.assertEqual({name.strip() for name in workflows.split(",")}, {"CI", "Platform probes"})
        self.assertIn("name: Platform probes\n", read("platform-probes.yml"))

    def test_a_release_waits_for_the_probes(self):
        release = read("release.yml")
        self.assertIn("uses: ./.github/workflows/platform-probes.yml", release)
        publish = re.search(r"^  publish:\n(?:    .*\n)*?    needs: \[(.*)\]", release, re.M).group(1)
        self.assertIn("probes", [name.strip() for name in publish.split(",")])


if __name__ == "__main__":
    unittest.main()
