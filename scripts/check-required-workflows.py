#!/usr/bin/env python3
"""CI guard: the workflows that produce required checks report on every run.

A required status check that does not report leaves its pull request pending
forever, and a queued one waiting until the merge queue times out. So a
workflow in `REQUIRED_WORKFLOWS` must

* list `pull_request:` and `merge_group:` in its `on:` block, and
* have no `paths:` / `paths-ignore:` filter under `pull_request:` (a check that
  should not run in full on every pull request decides inside the workflow and
  lets its aggregate job pass instead).

`REQUIRED_WORKFLOWS` is the list of workflows that carry a required check in
the repository's branch rules. The rules are not readable from a pull request's
token, so the list is kept here by hand: add a workflow in the same change that
makes one of its jobs required, and remove it when none is any more.

Usage: check-required-workflows.py [WORKFLOWS_DIR]   (default `.github/workflows`)
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

REQUIRED_WORKFLOWS = ("ci.yml", "publishable.yml")


def on_block(source: str) -> list[str] | None:
    """Return the lines under the top-level `on:` key, or None when there is none."""
    lines = source.splitlines()
    for index, line in enumerate(lines):
        if re.match(r"^(?:on|'on'|\"on\"):\s*(?:#.*)?$", line):
            block: list[str] = []
            for follower in lines[index + 1 :]:
                if follower and not follower[0].isspace() and not follower.startswith("#"):
                    break
                block.append(follower)
            return block
    return None


def find_violations(source: str) -> list[str]:
    block = on_block(source)
    if block is None:
        return ["has no block-style `on:` with its triggers"]
    code = [ln.split(" #", 1)[0].rstrip() for ln in block if not ln.strip().startswith("#")]
    events = [ln.strip() for ln in code if re.match(r"^  [a-z_]+:", ln)]
    problems = []
    for event in ("pull_request", "merge_group"):
        if not any(e.startswith(f"{event}:") for e in events):
            problems.append(f"`on:` does not list `{event}:`")
    in_pull_request = False
    for ln in code:
        if re.match(r"^  [a-z_]+:", ln):
            in_pull_request = ln.strip().startswith("pull_request:")
        elif in_pull_request and re.match(r"^\s{4}(paths|paths-ignore):", ln):
            key = ln.strip().split(":", 1)[0]
            problems.append(
                f"`pull_request:` has a `{key}` filter, so the check stays pending on other pull requests"
            )
    return problems


def main(argv: list[str]) -> int:
    root = Path(argv[1] if len(argv) > 1 else ".github/workflows")
    failed = False
    for name in REQUIRED_WORKFLOWS:
        path = root / name
        if not path.is_file():
            print(f"{path}: listed in REQUIRED_WORKFLOWS but missing")
            failed = True
            continue
        for problem in find_violations(path.read_text(encoding="utf-8")):
            print(f"{path}: {problem}")
            failed = True
    if failed:
        return 1
    print(f"{len(REQUIRED_WORKFLOWS)} required workflows: pull_request and merge_group, no path filter")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
