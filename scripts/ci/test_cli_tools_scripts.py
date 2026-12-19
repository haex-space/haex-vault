"""Runs the tests of the maintainer scripts in scripts/cli-tools (spec 094) in the same CI step as
the other script tests, which discovers only this folder."""

from pathlib import Path
import unittest

CLI_TOOLS = Path(__file__).resolve().parents[1] / "cli-tools"


def load_tests(loader, tests, pattern):
    # A loader of its own: `discover` moves its loader's top-level directory to CLI_TOOLS, and the
    # shared one then rejects every test module of scripts/ci discovered after this one.
    tests.addTests(unittest.TestLoader().discover(str(CLI_TOOLS), pattern="test_*.py", top_level_dir=str(CLI_TOOLS)))
    return tests
