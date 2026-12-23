#!/usr/bin/env python3
"""Tests for `check-checkout-tag-ref.py`."""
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
    "check_checkout_tag_ref", SCRIPTS_DIR / "check-checkout-tag-ref.py"
)
assert _spec is not None and _spec.loader is not None
check_checkout_tag_ref = importlib.util.module_from_spec(_spec)
sys.modules["check_checkout_tag_ref"] = check_checkout_tag_ref
_spec.loader.exec_module(check_checkout_tag_ref)


def _count(source: str) -> int:
    return len(check_checkout_tag_ref.find_violations(source))


class FindViolationsTest(unittest.TestCase):
    def test_ref_is_the_bare_tag_input_then_it_is_reported(self) -> None:
        self.assertEqual(_count("        with:\n          ref: ${{ inputs.tag }}\n"), 1)

    def test_ref_falls_back_from_the_bare_tag_input_then_it_is_reported(self) -> None:
        self.assertEqual(_count("          ref: ${{ inputs.tag || github.ref }}\n"), 1)

    def test_ref_reads_the_event_inputs_form_then_it_is_reported(self) -> None:
        self.assertEqual(_count("          ref: ${{ github.event.inputs.release_tag }}\n"), 1)

    def test_ref_is_a_list_item_key_then_it_is_reported(self) -> None:
        self.assertEqual(_count("      - ref: ${{ inputs.tag }}\n"), 1)

    def test_ref_qualifies_the_tag_input_then_nothing_is_reported(self) -> None:
        src = "          ref: ${{ format('refs/tags/{0}', inputs.tag) }}\n"
        self.assertEqual(_count(src), 0)

    def test_ref_qualifies_the_tag_input_with_a_fallback_then_nothing_is_reported(self) -> None:
        src = "          ref: ${{ inputs.tag && format('refs/tags/{0}', inputs.tag) || github.ref }}\n"
        self.assertEqual(_count(src), 0)

    def test_ref_reads_an_input_that_is_not_a_tag_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("          ref: ${{ inputs.ref || github.sha }}\n"), 0)

    def test_ref_is_the_event_sha_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("          ref: ${{ github.sha }}\n"), 0)

    def test_a_comment_mentions_the_bare_form_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("          # ref: ${{ inputs.tag }}\n"), 0)

    def test_a_non_ref_key_reads_the_tag_input_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("          tag: ${{ inputs.tag || github.ref_name }}\n"), 0)


class MainTest(unittest.TestCase):
    def _run(self, files: dict[str, str]) -> tuple[int, str]:
        with TemporaryDirectory() as tmp:
            for name, text in files.items():
                (Path(tmp) / name).write_text(text, encoding="utf-8")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = check_checkout_tag_ref.main(["check-checkout-tag-ref.py", tmp])
            return code, out.getvalue() + err.getvalue()

    def test_every_tag_checkout_is_qualified_then_it_exits_zero(self) -> None:
        code, _ = self._run({"a.yml": "          ref: ${{ format('refs/tags/{0}', inputs.tag) }}\n"})
        self.assertEqual(code, 0)

    def test_one_workflow_checks_out_a_bare_tag_then_it_exits_one_and_names_the_file(self) -> None:
        code, out = self._run(
            {"a.yml": "          ref: ${{ github.sha }}\n", "b.yml": "          ref: ${{ inputs.tag }}\n"}
        )
        self.assertEqual(code, 1)
        self.assertIn("b.yml:1", out)

    def test_there_are_no_workflow_files_then_it_exits_one(self) -> None:
        code, _ = self._run({})
        self.assertEqual(code, 1)


class LiveTreeTest(unittest.TestCase):
    def test_the_repository_workflows_check_tags_out_by_full_name_then_it_exits_zero(self) -> None:
        root = SCRIPTS_DIR.parent / ".github" / "workflows"
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
            code = check_checkout_tag_ref.main(["check-checkout-tag-ref.py", str(root)])
        self.assertEqual(code, 0, out.getvalue())


if __name__ == "__main__":
    unittest.main()
