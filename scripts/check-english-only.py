#!/usr/bin/env python3
"""CI guard: tracked text files are written in English.

A tracked text file may contain Japanese or Korean characters only where
`ci/english-only-baseline.json` says it does, and only as many lines as it
says. The files in the baseline are test data (multi-byte lyrics, UTF-8 and
column-width cases), their golden outputs, and the localized MIME description;
none of them is prose. A new file with such characters, or more lines in a
listed one, fails and names the lines; a count below the baseline fails too,
so a removal lowers the baseline in the same change.

Text that is not in a file (the title, body and commit messages of a pull
request) is checked by `check-pr-metadata.py`.

Binary files (images, fonts) are skipped: `git grep -I` does not search them.

Usage: check-english-only.py [--write-baseline]
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
BASELINE = REPO_ROOT / "ci" / "english-only-baseline.json"
# Hiragana and katakana, CJK ideographs (and extension A), Hangul, half-width kana.
RANGES = ("3040-30FF", "3400-4DBF", "4E00-9FFF", "AC00-D7AF", "1100-11FF", "FF65-FF9F")


def scan() -> dict[str, list[int]]:
    """Return `{path: [line numbers]}` for every tracked text file with such a character."""
    result = subprocess.run(
        ["git", "grep", "-I", "-n", "-P", "--no-color", _pcre()],
        cwd=REPO_ROOT, capture_output=True, text=True,
    )
    if result.returncode not in (0, 1):
        raise SystemExit(f"git grep failed: {result.stderr.strip()}")
    found: dict[str, list[int]] = {}
    for line in result.stdout.splitlines():
        match = re.match(r"^(.*?):(\d+):", line)
        if match:
            found.setdefault(match.group(1), []).append(int(match.group(2)))
    return found


def _pcre() -> str:
    """The character class as a PCRE pattern (`git grep -P` matches code points)."""
    return "[" + "".join("\\x{%s}-\\x{%s}" % tuple(r.split("-")) for r in RANGES) + "]"


def compare(found: dict[str, list[int]], baseline: dict[str, int]) -> list[str]:
    problems: list[str] = []
    for path, lines in sorted(found.items()):
        allowed = baseline.get(path)
        if allowed is None:
            problems.append(
                f"{path}: Japanese or Korean characters on line(s) {', '.join(map(str, lines[:8]))}; "
                "write it in English (or, for test data, add the file to ci/english-only-baseline.json)"
            )
        elif len(lines) > allowed:
            problems.append(
                f"{path}: {len(lines)} lines with Japanese or Korean characters, baseline {allowed}; "
                f"lines {', '.join(map(str, lines[:8]))}"
            )
        elif len(lines) < allowed:
            problems.append(f"{path}: {len(lines)} such lines, baseline {allowed}; lower the baseline")
    for path in sorted(set(baseline) - set(found)):
        problems.append(f"{path}: no such characters any more (or the file is gone); remove it from the baseline")
    return problems


def main(argv: list[str]) -> int:
    found = scan()
    if "--write-baseline" in argv[1:]:
        BASELINE.write_text(
            json.dumps({p: len(l) for p, l in sorted(found.items())}, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        print(f"wrote {BASELINE.relative_to(REPO_ROOT)} ({len(found)} files)")
        return 0
    baseline = json.loads(BASELINE.read_text(encoding="utf-8"))
    problems = compare(found, baseline)
    for problem in problems:
        print(problem)
    if problems:
        return 1
    print(f"{len(found)} tracked text files carry Japanese or Korean characters, all as baselined test data")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
