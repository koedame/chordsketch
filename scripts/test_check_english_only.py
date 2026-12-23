#!/usr/bin/env python3
"""Tests for `check-english-only.py`."""
from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import sys
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "check_english_only", SCRIPTS_DIR / "check-english-only.py"
)
assert _spec is not None and _spec.loader is not None
check_english_only = importlib.util.module_from_spec(_spec)
sys.modules["check_english_only"] = check_english_only
_spec.loader.exec_module(check_english_only)


class CompareTest(unittest.TestCase):
    def test_a_listed_file_has_its_baselined_count_then_nothing_is_reported(self) -> None:
        self.assertEqual(check_english_only.compare({"a.rs": [3, 9]}, {"a.rs": 2}), [])

    def test_a_new_file_has_such_a_line_then_it_is_reported_with_the_line(self) -> None:
        got = check_english_only.compare({"docs/new.md": [7]}, {})
        self.assertEqual(len(got), 1)
        self.assertIn("docs/new.md", got[0])
        self.assertIn("7", got[0])

    def test_a_listed_file_gains_a_line_then_it_is_reported(self) -> None:
        got = check_english_only.compare({"a.rs": [1, 2, 3]}, {"a.rs": 2})
        self.assertEqual(len(got), 1)

    def test_a_listed_file_loses_a_line_then_the_baseline_must_drop(self) -> None:
        got = check_english_only.compare({"a.rs": [1]}, {"a.rs": 2})
        self.assertEqual(len(got), 1)
        self.assertIn("lower the baseline", got[0])

    def test_a_listed_file_no_longer_has_any_then_it_must_leave_the_baseline(self) -> None:
        got = check_english_only.compare({}, {"gone.rs": 1})
        self.assertEqual(len(got), 1)


class LiveTreeTest(unittest.TestCase):
    def test_the_tracked_files_match_the_baseline_then_it_exits_zero(self) -> None:
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = check_english_only.main(["check-english-only.py"])
        self.assertEqual(code, 0, out.getvalue())

    def test_the_baseline_lists_only_files_that_exist_then_every_path_is_tracked(self) -> None:
        baseline = json.loads(check_english_only.BASELINE.read_text(encoding="utf-8"))
        for path in baseline:
            self.assertTrue((check_english_only.REPO_ROOT / path).is_file(), path)


if __name__ == "__main__":
    unittest.main()
