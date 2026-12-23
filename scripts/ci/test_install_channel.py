"""Spec 124: the tests read from each method's own metadata which versions it serves, and run the page's commands."""

import contextlib
import io
from pathlib import Path
import sys
import tarfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install_channel  # noqa: E402
import install_commands  # noqa: E402
import install_test_matrix  # noqa: E402

PACKAGES = """Package: haex-vault
Architecture: amd64
Version: 3.2.10

Package: haex-vault-tools
Version: 9.0.0

Package: haex-vault
Version: 3.2.9
"""
REPOMD = b"""<repomd xmlns="http://linux.duke.edu/metadata/repo">
<data type="filelists"><location href="repodata/f.xml.gz"/></data>
<data type="primary"><location href="repodata/p.xml.gz"/></data></repomd>"""
PRIMARY = b"""<metadata xmlns="http://linux.duke.edu/metadata/common">
<package type="rpm"><name>haex-vault</name><version epoch="0" ver="3.2.3" rel="1"/></package>
<package type="rpm"><name>other</name><version epoch="0" ver="1.0" rel="1"/></package></metadata>"""


def pacman_database(*names):
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w") as archive:
        for name in names:
            archive.addfile(tarfile.TarInfo(f"{name}/desc"))
    return data.getvalue()


class ServedVersionsTest(unittest.TestCase):
    def test_apt_lists_only_the_package_itself(self):
        self.assertEqual(install_channel.apt_versions(PACKAGES), ["3.2.10", "3.2.9"])

    def test_rpm_reads_the_primary_metadata(self):
        self.assertEqual(install_channel.rpm_primary_location(REPOMD), "repodata/p.xml.gz")
        self.assertEqual(install_channel.rpm_versions(PRIMARY), ["3.2.3"])

    def test_pacman_reads_the_database_folders(self):
        database = pacman_database("haex-vault-3.2.3-1", "haex-vault-tools-1.0-1")
        self.assertEqual(install_channel.pacman_versions(database), ["3.2.3"])

    def test_the_cask_names_its_version(self):
        self.assertEqual(install_channel.cask_versions('cask "haex-vault" do\n  version "3.2.2"\n'), ["3.2.2"])

    def test_versions_are_compared_as_numbers(self):
        self.assertEqual(install_channel.previous(["3.2.9", "3.2.10", "3.3.0"], "3.3.0"), "3.2.10")
        self.assertEqual(install_channel.previous(["3.3.0"], "3.3.0"), "")

    def test_the_candidate_channel_has_its_own_addresses(self):
        asked = []

        def fetch(url):
            asked.append(url)
            return REPOMD if url.endswith("repomd.xml") else PRIMARY

        with mock.patch.object(install_channel, "fetch", fetch):
            self.assertEqual(install_channel.served("dnf", "candidate"), ["3.2.3"])
        self.assertEqual(asked[0], "https://rpm.haex.space/candidate/repodata/repomd.xml")
        self.assertEqual(asked[1], "https://rpm.haex.space/candidate/repodata/p.xml.gz")

    def test_a_timeout_names_what_was_served(self):
        for answer, expected in (
            (mock.Mock(return_value=["3.2.2"]), "it serves 3.2.2"),
            (mock.Mock(side_effect=install_channel.NotServed("HTTP 404")), "it did not answer: HTTP 404"),
        ):
            output = io.StringIO()
            with mock.patch.object(install_channel, "served", answer), contextlib.redirect_stdout(output):
                self.assertEqual(install_channel.wait("apt", "stable", "3.2.3", 0), 1)
            self.assertIn(f"::error::apt stable does not serve 3.2.3 after 0 min; {expected}", output.getvalue())


class CommandsTest(unittest.TestCase):
    def test_every_repository_method_reaches_only_its_candidate_channel(self):
        for method in install_test_matrix.load_methods():
            if method["kind"] != "repository":
                continue
            with self.subTest(method["id"]):
                files = install_commands.files(method)
                self.assertEqual(files["install-stable.sh"], method["commands"]["install"] + "\n")
                self.assertNotIn("candidate", files["install-stable.sh"])
                for replacement in method["candidate"]:
                    self.assertIn(replacement["to"], files["install-candidate.sh"])
                    # The candidate's address may start with the stable one (rpm.haex.space/candidate/).
                    rest = files["install-candidate.sh"].replace(replacement["to"], "")
                    self.assertNotIn(replacement["from"], rest)

    def test_a_download_has_no_commands(self):
        with self.assertRaisesRegex(ValueError, "deb has no commands"):
            install_commands.files({"id": "deb", "kind": "download"})


if __name__ == "__main__":
    unittest.main()
