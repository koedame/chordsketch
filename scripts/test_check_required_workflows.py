#!/usr/bin/env python3
"""Tests for `check-required-workflows.py`."""
from __future__ import annotations

import contextlib
import importlib.util
import io
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

SCRIPTS_DIR = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "check_required_workflows", SCRIPTS_DIR / "check-required-workflows.py"
)
assert _spec is not None and _spec.loader is not None
mod = importlib.util.module_from_spec(_spec)
sys.modules["check_required_workflows"] = mod
_spec.loader.exec_module(mod)

GOOD = "name: X\non:\n  push:\n    branches: [main]\n  pull_request:\n  merge_group:\njobs:\n  a: {}\n"


class FindViolationsTest(unittest.TestCase):
    def test_both_triggers_and_no_filter_then_nothing_is_reported(self) -> None:
        self.assertEqual(mod.find_violations(GOOD), [])

    def test_merge_group_is_missing_then_it_is_reported(self) -> None:
        got = mod.find_violations(GOOD.replace("  merge_group:\n", ""))
        self.assertEqual(len(got), 1)
        self.assertIn("merge_group", got[0])

    def test_pull_request_is_missing_then_it_is_reported(self) -> None:
        got = mod.find_violations(GOOD.replace("  pull_request:\n", ""))
        self.assertEqual(len(got), 1)
        self.assertIn("pull_request", got[0])

    def test_pull_request_has_a_paths_filter_then_it_is_reported(self) -> None:
        src = GOOD.replace("  pull_request:\n", "  pull_request:\n    paths:\n      - 'a/**'\n")
        self.assertEqual(len(mod.find_violations(src)), 1)

    def test_pull_request_has_a_paths_ignore_filter_then_it_is_reported(self) -> None:
        src = GOOD.replace("  pull_request:\n", "  pull_request:\n    paths-ignore: ['a/**']\n")
        self.assertEqual(len(mod.find_violations(src)), 1)

    def test_only_push_has_a_paths_filter_then_nothing_is_reported(self) -> None:
        src = GOOD.replace("    branches: [main]\n", "    branches: [main]\n    paths:\n      - 'a/**'\n")
        self.assertEqual(mod.find_violations(src), [])

    def test_a_comment_mentions_merge_group_then_it_does_not_count(self) -> None:
        src = GOOD.replace("  merge_group:\n", "  # merge_group:\n")
        self.assertEqual(len(mod.find_violations(src)), 1)


class MainTest(unittest.TestCase):
    def _run(self, files: dict[str, str]) -> int:
        with TemporaryDirectory() as tmp:
            for name, text in files.items():
                (Path(tmp) / name).write_text(text, encoding="utf-8")
            with contextlib.redirect_stdout(io.StringIO()):
                return mod.main(["x", tmp])

    def test_every_required_workflow_is_fine_then_it_exits_zero(self) -> None:
        self.assertEqual(self._run({n: GOOD for n in mod.REQUIRED_WORKFLOWS}), 0)

    def test_a_required_workflow_is_missing_then_it_exits_one(self) -> None:
        self.assertEqual(self._run({}), 1)


class LiveTreeTest(unittest.TestCase):
    def test_the_repository_workflows_are_fine_then_it_exits_zero(self) -> None:
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = mod.main(["x", str(SCRIPTS_DIR.parent / ".github" / "workflows")])
        self.assertEqual(code, 0, out.getvalue())


if __name__ == "__main__":
    unittest.main()
