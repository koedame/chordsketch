#!/usr/bin/env python3
"""Tests that the Zed extension can be installed from a checkout.

Zed installs a dev extension by building `packages/zed-extension` with Cargo
and fetching the grammar at the commit `extension.toml` names. No workflow
runs Zed, so these are the two steps that can break unnoticed.
"""

from __future__ import annotations

import re
import subprocess
import tomllib
import unittest
from pathlib import Path

EXTENSION_DIR = Path(__file__).resolve().parent.parent / "packages" / "zed-extension"


class ZedExtensionInstallTest(unittest.TestCase):
    def test_cargo_accepts_the_extension_crate_when_built_from_a_checkout(self):
        result = subprocess.run(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            cwd=EXTENSION_DIR,
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_every_grammar_is_pinned_to_a_full_commit_hash(self):
        with (EXTENSION_DIR / "extension.toml").open("rb") as handle:
            grammars = tomllib.load(handle)["grammars"]
        self.assertTrue(grammars)
        for name, grammar in grammars.items():
            with self.subTest(grammar=name):
                self.assertRegex(grammar["rev"], re.compile(r"^[0-9a-f]{40}$"))


if __name__ == "__main__":
    unittest.main()
