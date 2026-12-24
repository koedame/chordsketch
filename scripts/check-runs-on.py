#!/usr/bin/env python3
"""Fail when a workflow can run a job on a self-hosted runner.

This repository is public, so a pull request from a fork runs workflow code
on whatever runner `runs-on` names. A self-hosted runner would run that code
on the maintainer's machine, so no workflow may name one or read the runner
from a variable that could be set to one.

Checked in every `.github/workflows/*.yml` / `*.yaml`:

- `runs-on:`, and a matrix `runner:` / `os:` key, must not read `vars.`
  (a repository variable can be set to a self-hosted label at any time);
  this covers the value after the key and, for a block-style `runs-on:`,
  every following line of the block;
- no non-comment line may contain `self-hosted`.

On top of that, every runner label must come from `ALLOWED_LABELS` (or be a
`matrix.*` expression), so a floating alias such as `ubuntu-latest`, or an old
image, cannot be introduced by accident; and every workflow that runs a job on
macOS must declare a top-level `concurrency:` block of one of the shapes
that keep the account's macOS slots from piling up.

Usage: check-runs-on.py [WORKFLOWS_DIR]   (default `.github/workflows`)
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

KEY = re.compile(r"^(\s*)(?:-\s+)?(runs-on|runner|os)\s*:(.*)$")
VARS = re.compile(r"\bvars\s*[.\[]")
SELF_HOSTED = re.compile(r"self-hosted", re.IGNORECASE)


# Runner labels a job may name. Linux is pinned to one image; macOS and Windows
# use the hosted alias, which is the only form GitHub offers for them, except
# `macos-15-intel`: the Intel pool is a separate pool from the arm64 one
# `macos-latest` draws on, for a check that does not depend on the architecture.
ALLOWED_LABELS = frozenset(
    {"ubuntu-24.04", "ubuntu-24.04-arm", "macos-latest", "macos-15-intel", "windows-latest"}
)
# Labels allowed only in one workflow (and only for the named key). The
# desktop bundles link the build host's webkit2gtk, so the runner label is the
# support floor of the shipped Linux package. `ci.yml`'s `Test` matrix keeps
# `ubuntu-latest` as the `os` cell because required checks are matched by that
# name; the cell's real runner comes from an `include` entry.
LABEL_EXCEPTIONS = {
    ("desktop-build.yml", "runner"): frozenset({"ubuntu-22.04"}),
    ("desktop-release.yml", "runner"): frozenset({"ubuntu-22.04"}),
    ("ci.yml", "os"): frozenset({"ubuntu-latest"}),
}
MATRIX_EXPRESSION = re.compile(
    r"^\$\{\{\s*matrix\.[\w.]+(?:\s*\|\|\s*matrix\.[\w.]+)*\s*\}\}$"
)

INPUT_RUNNER_EXPRESSION = re.compile(
    r"^\$\{\{\s*inputs\.runner\s*\|\|\s*'(?:macos-latest|ubuntu-24\.04)'\s*\}\}$"
)

_LABEL = "(?:" + "|".join(re.escape(label) for label in sorted(ALLOWED_LABELS)) + ")"
EVENT_RUNNER_EXPRESSION = re.compile(
    rf"^\$\{{\{{\s*github\.event_name\s*==\s*'[a-z_]+'\s*&&\s*'{_LABEL}'\s*\|\|\s*'{_LABEL}'\s*\}}\}}$"
)

# The macOS runner a workflow picks: the arm64 pool (`macos-latest`) only for a
# release (a tag) or a manual run, the Intel pool for everything else (pull
# requests, the merge queue, pushes to `main`). The arm64 pool is short of
# runners, and a job waiting for one is cancelled after hours without running a
# step; nothing a push to `main` builds is published.
RELEASE_RUNNER_EXPRESSION = re.compile(
    r"^\$\{\{\s*\(\s*github\.ref_type\s*==\s*'tag'\s*\|\|\s*"
    r"github\.event_name\s*==\s*'workflow_dispatch'\s*\)\s*&&\s*"
    rf"'{_LABEL}'\s*\|\|\s*'{_LABEL}'\s*\}}\}}$"
)

PR_SCOPED_GROUP = "github.event.pull_request.number || github.ref"
PR_SCOPED_CANCEL = "${{ github.event_name == 'pull_request' }}"
# A merge-queue group is named after its PR and base commit, so the same group
# arriving again is the same entry queued again; the earlier run is stale.
QUEUE_AWARE_CANCEL = (
    "${{ github.event_name == 'pull_request' || github.event_name == 'merge_group' }}"
)


def _values(raw: str) -> list[str]:
    """Split the value after `key:` into labels (a scalar or a flow list)."""
    value = raw.split(" #", 1)[0].strip()
    if value.startswith("[") and value.endswith("]"):
        items = [item.strip() for item in value[1:-1].split(",")]
    else:
        items = [value]
    return [item.strip("'\"") for item in items if item]


def find_label_violations(source: str, name: str) -> list[tuple[int, str, str]]:
    """Return `(line, reason, text)` for every runner label outside the allowlist."""
    violations: list[tuple[int, str, str]] = []
    block_indent: int | None = None
    for number, line in enumerate(source.splitlines(), start=1):
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip())
        if block_indent is not None and indent <= block_indent:
            block_indent = None
        code = line.split(" #", 1)[0]
        labels: list[tuple[str, str]] = []
        match = KEY.match(code)
        if match is not None:
            key = match.group(2)
            labels = [(key, label) for label in _values(match.group(3))]
            if key == "runs-on" and not match.group(3).strip():
                block_indent = len(match.group(1))
        elif block_indent is not None and stripped.startswith("- "):
            labels = [("runs-on", label) for label in _values(stripped[2:])]
        for key, label in labels:
            if (
                label in ALLOWED_LABELS
                or label in LABEL_EXCEPTIONS.get((name, key), ())
                or MATRIX_EXPRESSION.match(label)
                or INPUT_RUNNER_EXPRESSION.match(label)
                or EVENT_RUNNER_EXPRESSION.match(label)
                or RELEASE_RUNNER_EXPRESSION.match(label)
            ):
                continue
            violations.append(
                (number, f"`{key}` names `{label}`, which is not an allowed runner", line)
            )
    return violations


def find_concurrency_violations(source: str) -> list[tuple[int, str, str]]:
    """Return a violation when a macOS workflow lacks the required `concurrency:` shape."""
    lines = source.splitlines()
    code_lines = [ln.split(" #", 1)[0] for ln in lines if not ln.strip().startswith("#")]
    if not any("macos-" in ln for ln in code_lines):
        return []
    group = cancel = None
    in_block = False
    for ln in lines:
        if ln.startswith("concurrency:"):
            in_block = True
            continue
        if in_block:
            if ln and not ln[0].isspace():
                break
            code = ln.split(" #", 1)[0].strip()
            if code.startswith("group:"):
                group = code[len("group:") :].strip()
            elif code.startswith("cancel-in-progress:"):
                cancel = code[len("cancel-in-progress:") :].strip()
    if group is None or cancel is None:
        return [
            (1, "runs a job on macOS but has no top-level `concurrency:` with `group` and `cancel-in-progress`", "")
        ]
    if cancel == "false" or (
        PR_SCOPED_GROUP in group and cancel in (PR_SCOPED_CANCEL, QUEUE_AWARE_CANCEL)
    ):
        return []
    return [
        (
            1,
            "macOS `concurrency:` must be `group: <name>-${{ github.event.pull_request.number || github.ref }}` "
            "with `cancel-in-progress: ${{ github.event_name == 'pull_request' }}` (optionally "
            "`|| github.event_name == 'merge_group'`), or `cancel-in-progress: false` "
            f"for a release workflow (found group `{group}`, cancel-in-progress `{cancel}`)",
            "",
        )
    ]


def find_violations(source: str) -> list[tuple[int, str, str]]:
    """Return `(line number, reason, line)` for every violation in `source`."""
    violations: list[tuple[int, str, str]] = []
    block_indent: int | None = None
    for number, line in enumerate(source.splitlines(), start=1):
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip())
        if block_indent is not None and indent <= block_indent:
            block_indent = None
        code = line.split(" #", 1)[0]
        if SELF_HOSTED.search(code):
            violations.append((number, "names a self-hosted runner", line))
            continue
        match = KEY.match(code)
        in_block = block_indent is not None
        if match is not None:
            value = match.group(3)
            if VARS.search(value):
                violations.append((number, f"`{match.group(2)}` reads `vars.`", line))
                continue
            if match.group(2) == "runs-on" and not value.strip():
                block_indent = len(match.group(1))
        elif in_block and VARS.search(code):
            violations.append((number, "`runs-on` reads `vars.`", line))
    return violations


def main(argv: list[str]) -> int:
    root = Path(argv[1] if len(argv) > 1 else ".github/workflows")
    files = sorted([*root.glob("*.yml"), *root.glob("*.yaml")])
    if not files:
        print(f"no workflow files under {root}", file=sys.stderr)
        return 1
    failed = False
    for path in files:
        text = path.read_text(encoding="utf-8")
        found = [
            *find_violations(text),
            *find_label_violations(text, path.name),
            *find_concurrency_violations(text),
        ]
        for number, reason, line in sorted(found):
            failed = True
            print(f"{path}:{number}: {reason}\n  {line.strip()}")
    if failed:
        print(
            "\nLinux jobs must use `runs-on: ubuntu-24.04`; macOS workflows need a `concurrency:` block. The repository is public:"
            "\na fork's pull request could run arbitrary code on a self-hosted runner,"
            "\nor on whatever a repository variable is later set to.",
            file=sys.stderr,
        )
        return 1
    print(f"{len(files)} workflow files: allowed runner labels only, none variable-selected or self-hosted")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
