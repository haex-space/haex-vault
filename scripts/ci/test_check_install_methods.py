"""Spec 124 (FR-016): the install methods check accepts the repository and names each broken rule."""

import copy
import importlib.util
import json
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location(
    "check_install_methods", Path(__file__).with_name("check-install-methods.py")
)
CHECK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK)

SCHEMA = json.loads(CHECK.SCHEMA.read_text(encoding="utf-8"))
BUILT = {
    "haexvault-{version}-linux-x86_64.deb",
    "haexvault-{version}-linux-x86_64.rpm",
}
WORKFLOW = (
    "matrix: ${{ fromJSON(needs.matrix.outputs.linux) }}\n"
    "matrix: ${{ fromJSON(needs.matrix.outputs.repository) }}"
)
REPOSITORY = {
    "id": "apt",
    "platform": "linux",
    "kind": "repository",
    "commands": {
        "install": 'echo "deb [arch=amd64] https://apt.haex.space stable main"\nsudo apt install haex-vault',
        "update": "sudo apt update && sudo apt upgrade",
    },
    "candidate": [
        {"from": "https://apt.haex.space stable main", "to": "https://apt.haex.space candidate main"}
    ],
    "systems": [{"name": "Ubuntu 24.04", "image": "ubuntu:24.04"}],
}


def methods():
    return {
        "version": 1,
        "methods": [
            {
                "id": "deb",
                "platform": "linux",
                "kind": "download",
                "files": ["haexvault-{version}-linux-x86_64.deb"],
                "systems": [{"name": "Ubuntu 24.04", "image": "ubuntu:24.04"}],
            },
            {
                "id": "rpm",
                "platform": "linux",
                "kind": "download",
                "files": ["haexvault-{version}-linux-x86_64.rpm"],
                "systems": [{"name": "Fedora 43", "image": "fedora:43"}],
            },
            copy.deepcopy(REPOSITORY),
        ],
    }


def errors(data, built=BUILT, workflow=WORKFLOW):
    return CHECK.check(data, SCHEMA, built, workflow)


class InstallMethodsCheckTest(unittest.TestCase):
    def test_the_repository_passes(self):
        self.assertEqual(CHECK.main(), 0)

    def test_the_fixture_passes(self):
        self.assertEqual(errors(methods()), [])

    def test_the_release_files_are_read_from_the_workflows(self):
        built = CHECK.release_files(
            CHECK.DESKTOP_WORKFLOW.read_text(encoding="utf-8"),
            CHECK.ANDROID_WORKFLOW.read_text(encoding="utf-8"),
        )
        self.assertIn("haexvault-{version}-linux-x86_64.AppImage", built)
        self.assertIn("haexvault-{version}-windows-x86_64.msi", built)
        self.assertIn("haexvault-{version}-arm64.apk", built)
        self.assertEqual(len(built), 9)

    def test_a_schema_violation_is_named(self):
        data = methods()
        data["methods"][0]["kind"] = "store"
        self.assertTrue(any("'store' is not one of" in e for e in errors(data)))

    def test_a_boolean_does_not_match_the_numeric_version_constant(self):
        data = methods()
        data["version"] = True
        self.assertTrue(any("install-methods.json.version: must be 1" in e for e in errors(data)))

    def test_a_system_needs_an_image_or_a_runner(self):
        data = methods()
        data["methods"][0]["systems"] = [{"name": "Nowhere"}]
        self.assertTrue(any("must fit exactly one" in e for e in errors(data)))

    def test_a_linux_system_uses_its_approved_image(self):
        data = methods()
        data["methods"][0]["systems"][0]["image"] = "debian:13"
        self.assertIn(
            "deb on Ubuntu 24.04: image must be 'ubuntu:24.04', not 'debian:13'",
            errors(data),
        )

    def test_a_repository_needs_candidate_replacements(self):
        data = methods()
        del data["methods"][2]["candidate"]
        self.assertTrue(any("misses 'candidate'" in e for e in errors(data)))

    def test_a_duplicate_id_is_named(self):
        data = methods()
        data["methods"][1]["id"] = "deb"
        self.assertIn("deb: id used twice", errors(data))

    def test_a_file_the_release_does_not_build_is_named(self):
        data = methods()
        data["methods"][0]["files"] = ["haexvault-{version}-linux-riscv64.deb"]
        self.assertTrue(any("no release workflow builds haexvault-{version}-linux-riscv64.deb" in e for e in errors(data)))

    def test_a_built_file_without_a_method_is_named(self):
        data = methods()
        del data["methods"][1]
        self.assertIn(
            "haexvault-{version}-linux-x86_64.rpm: the release publishes it, but no install method tests it",
            errors(data),
        )

    def test_a_declared_file_must_be_selected_by_a_system(self):
        data = methods()
        del data["methods"][1]
        data["methods"][0]["files"].append("haexvault-{version}-linux-x86_64.rpm")
        data["methods"][0]["systems"][0]["files"] = [
            "haexvault-{version}-linux-x86_64.deb"
        ]
        self.assertIn(
            "haexvault-{version}-linux-x86_64.rpm: declared by an install method, but no system tests it",
            errors(data),
        )

    def test_a_candidate_text_missing_from_the_commands_is_named(self):
        data = methods()
        data["methods"][2]["candidate"][0]["from"] = "https://apt.haex.space nightly main"
        self.assertTrue(any("apt: candidate text" in e for e in errors(data)))

    def test_a_foreign_architecture_is_named(self):
        data = methods()
        data["methods"][2]["commands"]["install"] = data["methods"][2]["commands"]["install"].replace(
            "arch=amd64", "arch=amd64,arm64"
        )
        self.assertTrue(any("apt: install command names arm64" in e for e in errors(data)))

    def test_a_platform_without_a_job_is_named(self):
        self.assertTrue(
            any("install-tests.yml has no linux job" in e for e in errors(methods(), workflow=""))
        )

    def test_a_repository_method_without_a_job_is_named_per_part(self):
        found = errors(methods(), workflow=WORKFLOW.splitlines()[0])
        for part in ("candidate", "published"):
            self.assertTrue(any(f"no repository job for the {part} of: apt on Ubuntu 24.04" in e for e in found))


if __name__ == "__main__":
    unittest.main()
