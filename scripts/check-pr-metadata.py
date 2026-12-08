#!/usr/bin/env python3
"""Fail a pull request whose branch name, title, body or commit messages break
the repository's conventions.

Checked, for a pull request that is not opened by a bot:

* the head branch is `issue-<N>-<slug>`, `<type>/<slug>`, `batch-<date>-<N>...`
  or `dependabot/...` (dependabot's own branches are not checked further);
* an `issue-<N>-...` branch has a `Closes #<N>` line in the body;
* the title, the body and every commit message are English: no Japanese or
  Korean characters (trailer lines such as `Co-authored-by:` carry a person's
  display name and are not text we wrote, so they are skipped);
* the body and the commit messages do not name a GitHub handle (`@someone`)
  outside a code span, except the `@`-words that are not accounts;
* with `--require-sections`, the body has the `What`, `Why`, `Test results` and
  `Review summary` sections.

Everything comes from the environment (`PR_HEAD_REF`, `PR_TITLE`, `PR_BODY`,
`PR_AUTHOR_TYPE`) and from `git log <base>..<head>` (`PR_BASE_SHA`,
`PR_HEAD_SHA`), never from the command line, so text written by the author of
the pull request is never interpolated into a shell command.

Usage: check-pr-metadata.py [--require-sections]
"""
from __future__ import annotations

import os
import re
import subprocess
import sys

SLUG = r"[a-z0-9]+(?:[-.][a-z0-9]+)*"
BRANCH = re.compile(
    rf"^(?:issue-(?P<issue>\d+)-{SLUG}"
    rf"|batch-\d{{4}}-\d{{2}}-\d{{2}}-\d+(?:-\d+)*(?:-plus\d+)?"
    rf"|dependabot/[A-Za-z0-9_./-]+"
    rf"|[a-z]+/{SLUG})$"
)

# Hiragana, katakana, CJK ideographs (and extension A), Hangul, half-width kana.
CJK = re.compile(r"[\u3040-\u30ff\u3400-\u4dbf\u4e00-\u9fff\uac00-\ud7af\u1100-\u11ff\uff65-\uff9f]")

TRAILER = re.compile(r"(?im)^(?:co-authored-by|signed-off-by|reviewed-by):.*$")
FENCE = re.compile(r"```.*?```", re.DOTALL)
CODE_SPAN = re.compile(r"`[^`\n]*`")
HANDLE = re.compile(r"(?<![\w/@.`])@(?P<name>[A-Za-z0-9][A-Za-z0-9-]{0,38})(?![\w/@-])")
# `@`-words that are language or tool syntax, not accounts. Add a word here only
# when it is one; anything naming a person is what this check exists to catch.
AT_WORDS = frozenset(
    {
        "ts-ignore", "ts-expect-error", "ts-nocheck", "generated", "media",
        "media-nested", "font-face", "fontsource", "fontsource-variable",
        "unittest", "embedded", "fold", "indent", "comment", "900px",
    }
)

SECTIONS = ("what", "why", "test results", "review summary")


def strip_trailers(message: str) -> str:
    return TRAILER.sub("", message)


def check_branch(head_ref: str, body: str) -> list[str]:
    match = BRANCH.match(head_ref)
    if match is None:
        return [
            f"branch `{head_ref}` is not `issue-<N>-<slug>`, `<type>/<slug>` or "
            "`batch-<YYYY-MM-DD>-<N>...` (lowercase letters, digits, `-` and `.` in the slug)"
        ]
    issue = match.group("issue")
    if issue and not re.search(rf"(?im)^\s*(?:closes|fixes|resolves)\s+#{issue}\b", body):
        return [f"branch `{head_ref}` names issue #{issue}, but the body has no `Closes #{issue}` line"]
    return []


def check_english(label: str, text: str) -> list[str]:
    found = CJK.findall(strip_trailers(text))
    if not found:
        return []
    return [f"{label} contains Japanese or Korean characters ({''.join(found[:8])}); write it in English"]


def check_handles(label: str, text: str) -> list[str]:
    prose = CODE_SPAN.sub("", FENCE.sub("", strip_trailers(text)))
    names = sorted({m.group("name") for m in HANDLE.finditer(prose)} - AT_WORDS)
    if not names:
        return []
    return [
        f"{label} names GitHub handle(s) {', '.join('@' + n for n in names)}; "
        "describe the change without naming who said what (put real code in backticks)"
    ]


def check_sections(body: str) -> list[str]:
    headings = {m.group(1).strip().lower() for m in re.finditer(r"(?m)^#{2,3}\s+(.+?)\s*$", body)}
    # "Test result" / "Test results" are the same section.
    headings = {"test results" if h == "test result" else h for h in headings}
    missing = [s for s in SECTIONS if s not in headings]
    return [f"body has no `## {s.title()}` section" for s in missing]


def check(
    *,
    head_ref: str,
    title: str,
    body: str,
    commits: list[str],
    is_bot: bool,
    require_sections: bool = False,
) -> list[str]:
    problems: list[str] = []
    if head_ref.startswith("dependabot/") or is_bot:
        # Bots write their own branch names and bodies; only keep their text English.
        problems += check_english("title", title)
        return problems
    problems += check_branch(head_ref, body)
    problems += check_english("title", title)
    problems += check_english("body", body)
    problems += check_handles("body", body)
    for index, message in enumerate(commits, start=1):
        first = message.strip().splitlines()[0] if message.strip() else ""
        label = f"commit message {index} ({first[:50]!r})"
        problems += check_english(label, message)
        problems += check_handles(label, message)
    if require_sections:
        problems += check_sections(body)
    return problems


def read_commits(base: str, head: str) -> list[str]:
    out = subprocess.run(
        ["git", "log", "--format=%B%x1e", f"{base}..{head}"],
        check=True, capture_output=True, text=True,
    ).stdout
    return [m.strip("\n") for m in out.split("\x1e") if m.strip()]


def main(argv: list[str]) -> int:
    env = os.environ
    base, head = env.get("PR_BASE_SHA", ""), env.get("PR_HEAD_SHA", "")
    commits = read_commits(base, head) if base and head else []
    problems = check(
        head_ref=env.get("PR_HEAD_REF", ""),
        title=env.get("PR_TITLE", ""),
        body=env.get("PR_BODY", ""),
        commits=commits,
        is_bot=env.get("PR_AUTHOR_TYPE", "") == "Bot",
        require_sections="--require-sections" in argv[1:],
    )
    for problem in problems:
        print(f"- {problem}")
    if problems:
        return 1
    print(f"pull request metadata ok ({len(commits)} commit(s) checked)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
