#!/usr/bin/env python3
"""Tests for `scripts/public_api_compat.py`.

`cargo semver-checks` and crates.io are replaced by stand-ins, so the tests pin
what the script decides from an exit code, not what the tool finds.
"""
from __future__ import annotations

import contextlib
import io
import os
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import public_api_compat as compat  # noqa: E402

def on_crates_io(crate: str) -> bool:
    return True


def tool(minor: int, actual: int = 0):
    return lambda command: minor if "--release-type" in command else actual


class CheckTest(unittest.TestCase):
    def check(self, version: str, runner, published=on_crates_io) -> tuple[int, str]:
        out = io.StringIO()
        environment = {k: v for k, v in os.environ.items() if k != "GITHUB_STEP_SUMMARY"}
        with contextlib.redirect_stdout(out), mock.patch.dict(os.environ, environment, clear=True):
            code = compat.check({"chordsketch-chordpro": version}, published, runner)
        return code, out.getvalue()

    def test_an_unchanged_api_passes(self):
        code, out = self.check("1.2.0", tool(0))
        self.assertEqual(code, 0)
        self.assertIn("chordsketch-chordpro: compatible", out)

    def test_a_breaking_change_before_1_0_is_reported_and_passes(self):
        code, out = self.check("0.11.0", tool(compat.BREAKING, compat.BREAKING))
        self.assertEqual(code, 0)
        self.assertIn("::warning::chordsketch-chordpro breaks", out)

    def test_a_breaking_change_from_1_0_fails(self):
        code, out = self.check("1.2.0", tool(compat.BREAKING, compat.BREAKING))
        self.assertEqual(code, 1)
        self.assertIn("1.2.0 is not a new major version", out)

    def test_a_breaking_change_in_a_new_major_version_passes(self):
        code, out = self.check("2.0.0", tool(compat.BREAKING, 0))
        self.assertEqual(code, 0)
        self.assertIn("allowed in 2.0.0", out)

    def test_a_crate_that_was_never_published_is_skipped_without_running_the_tool(self):
        def unexpected(command):
            raise AssertionError(command)

        code, out = self.check("0.12.0", unexpected, published=lambda crate: False)
        self.assertEqual(code, 0)
        self.assertIn("skipped, not on crates.io yet", out)

    def test_a_tool_that_could_not_compare_is_not_a_pass(self):
        with self.assertRaisesRegex(RuntimeError, "could not compare chordsketch-chordpro .exit 101."):
            self.check("0.11.0", tool(101))

    def test_a_tool_that_fails_on_the_second_comparison_is_not_a_pass(self):
        code, _ = self.check("1.2.0", tool(compat.BREAKING, 101))
        self.assertEqual(code, 1)


class LibraryVersionsTest(unittest.TestCase):
    def test_every_published_crate_with_a_library_is_compared(self):
        versions = compat.library_versions()
        self.assertEqual(set(compat.CRATES) - set(versions), {"chordsketch"})


if __name__ == "__main__":
    unittest.main()
