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

GOOD_BODY = "## What\nx\n## Why\ny\n## Test Results\nz\n"


def run(head_ref="fix/transpose-sharps", title="Fix sharps", body=GOOD_BODY, commits=None,
        author_login="someone") -> list[str]:
    return check_pr_metadata.check(
        head_ref=head_ref, title=title, body=body, commits=commits or ["Fix sharps\n\nBody."],
        author_login=author_login,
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


class BodyShapeTest(unittest.TestCase):
    def test_body_has_no_headings_then_nothing_is_reported(self) -> None:
        self.assertEqual(run(body="Fix the key parser. It dropped a flat. Covered by a new unit test."), [])

    def test_body_is_empty_then_nothing_is_reported(self) -> None:
        self.assertEqual(run(body=""), [])


class BotTest(unittest.TestCase):
    def test_dependabot_branch_with_its_own_body_then_nothing_is_reported(self) -> None:
        self.assertEqual(
            run(head_ref="dependabot/cargo/x-1", body="Bumps x. @dependabot rebase",
                author_login="dependabot[bot]"),
            [],
        )

    def test_dependabot_is_the_author_of_a_branch_it_renamed_then_nothing_is_reported(self) -> None:
        self.assertEqual(
            run(head_ref="deps-bump", body="Bumps x. @dependabot rebase",
                author_login="dependabot[bot]"),
            [],
        )

    def test_dependabot_title_has_japanese_then_it_is_reported(self) -> None:
        self.assertEqual(
            len(run(head_ref="dependabot/cargo/x", title="\u66f4\u65b0", author_login="dependabot[bot]")), 1)

    def test_other_github_app_has_no_type_prefix_on_its_branch_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(head_ref="update-docs", author_login="koedame-dev[bot]")), 1)

    def test_other_github_app_names_a_handle_in_its_body_then_it_is_reported(self) -> None:
        self.assertEqual(len(run(body="Thanks @someone", author_login="koedame-dev[bot]")), 1)

    def test_other_github_app_has_japanese_in_a_commit_then_it_is_reported(self) -> None:
        self.assertEqual(
            len(run(commits=["Fix \u66f4\u65b0"], author_login="koedame-dev[bot]")), 1)


if __name__ == "__main__":
    unittest.main()
