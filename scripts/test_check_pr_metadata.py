#!/usr/bin/env python3
"""Tests for `check-pr-metadata.py`."""
from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "check_pr_metadata", SCRIPTS_DIR / "check-pr-metadata.py"
)
assert _spec is not None and _spec.loader is not None
check_pr_metadata = importlib.util.module_from_spec(_spec)
sys.modules["check_pr_metadata"] = check_pr_metadata
_spec.loader.exec_module(check_pr_metadata)

GOOD_BODY = "## What\nx\n## Why\ny\n## Test Results\nz\n## Review Summary\nw\n"


def run(head_ref="fix/transpose-sharps", title="Fix sharps", body=GOOD_BODY, commits=None,
        is_bot=False, require_sections=False) -> list[str]:
    return check_pr_metadata.check(
        head_ref=head_ref, title=title, body=body, commits=commits or ["Fix sharps\n\nBody."],
        is_bot=is_bot, require_sections=require_sections,
    )


class BranchTest(unittest.TestCase):
    def test_branch_is_type_slash_slug_then_nothing_is_reported(self) -> None:
        for ref in ("fix/transpose-sharps", "ci/pin-ubuntu-24.04", "chore/msrv-1.89",
                    "release/v0.9.1", "batch-2026-05-17-2433-2436-2449",
                    "batch-2026-05-17-1-2-3-4-plus6", "dependabot/cargo/x-1.2"):
            self.assertEqual(run(head_ref=ref), [], ref)

    def test_branch_has_no_type_prefix_then_it_is_reported(self) -> None:
        for ref in ("release-0.8.0", "fonts-self-hosted", "swift-package-update-0.7.0"):
            self.assertEqual(len(run(head_ref=ref)), 1, ref)

    def test_branch_has_capitals_or_underscores_then_it_is_reported(self) -> None:
        for ref in ("fix/Transpose", "fix/transpose_sharps", "Fix/x", "fix/"):
            self.assertEqual(len(run(head_ref=ref)), 1, ref)

    def test_issue_branch_body_closes_the_issue_then_nothing_is_reported(self) -> None:
        self.assertEqual(run(head_ref="issue-12-chord-parser", body="Closes #12\n"), [])

    def test_issue_branch_body_closes_another_issue_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(head_ref="issue-12-chord-parser", body="Closes #120\n")), 1)

    def test_issue_branch_body_has_no_closes_line_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(head_ref="issue-12-chord-parser", body="See #12\n")), 1)


class EnglishOnlyTest(unittest.TestCase):
    def test_title_has_japanese_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(title="\u30b3\u30fc\u30c9\u3092\u76f4\u3059")), 1)

    def test_body_has_korean_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(body=GOOD_BODY + "\ud55c\uad6d\uc5b4\n")), 1)

    def test_commit_message_has_kanji_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(commits=["Fix\n\n\u65e5\u672c\u8a9e"])), 1)

    def test_only_a_trailer_has_a_japanese_display_name_then_nothing_is_reported(self) -> None:
        msg = "Fix sharps\n\nCo-authored-by: \u3046\u3093\u3061 <1+someone@users.noreply.github.com>"
        self.assertEqual(run(commits=[msg]), [])

    def test_text_has_accented_latin_and_symbols_then_nothing_is_reported(self) -> None:
        self.assertEqual(run(title="Fix café résumé → ✓ 100% ♯"), [])


class HandleTest(unittest.TestCase):
    def test_body_names_a_handle_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(body=GOOD_BODY + "As @someone said, fix it\n")), 1)

    def test_commit_message_names_a_handle_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(commits=["Fix\n\nPer @someone"])), 1)

    def test_handle_is_in_a_code_span_or_fence_then_nothing_is_reported(self) -> None:
        body = GOOD_BODY + "Run `@claude` here\n```\n@someone\n```\n"
        self.assertEqual(run(body=body), [])

    def test_text_has_a_scoped_package_or_an_email_then_nothing_is_reported(self) -> None:
        body = GOOD_BODY + "Bump @chordsketch/react and mail me@example.com\n"
        self.assertEqual(run(body=body), [])

    def test_text_names_a_tool_directive_then_nothing_is_reported(self) -> None:
        self.assertEqual(run(commits=["Count @ts-expect-error and @generated markers"]), [])


class SectionsTest(unittest.TestCase):
    def test_body_has_all_four_sections_then_nothing_is_reported(self) -> None:
        self.assertEqual(run(require_sections=True), [])

    def test_body_lacks_two_sections_then_both_are_reported(self) -> None:
        got = run(body="## What\nx\n## Why\ny\n", require_sections=True)
        self.assertEqual(len(got), 2)

    def test_sections_are_not_required_by_default_then_an_empty_body_passes(self) -> None:
        self.assertEqual(run(body=""), [])


class BotTest(unittest.TestCase):
    def test_dependabot_branch_with_its_own_body_then_nothing_is_reported(self) -> None:
        self.assertEqual(
            run(head_ref="dependabot/cargo/x-1", body="Bumps x. @dependabot rebase", is_bot=True,
                require_sections=True),
            [],
        )

    def test_bot_title_has_japanese_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(head_ref="dependabot/cargo/x", title="\u66f4\u65b0", is_bot=True)), 1)


if __name__ == "__main__":
    unittest.main()
