#!/usr/bin/env python3
"""Fail when a workflow checks out a release tag by its bare name.

`actions/checkout` resolves an unqualified `ref:` to a branch before it
resolves it to a tag. A `ref:` that reads a tag input must therefore spell
the full `refs/tags/...` name, so that it can only ever name a tag.

Checked in every `.github/workflows/*.yml` / `*.yaml`: a `ref:` value that
reads an input whose name contains `tag` (`inputs.tag`,
`github.event.inputs.release_tag`, ...) must contain `refs/tags/`.

Usage: check-checkout-tag-ref.py [WORKFLOWS_DIR]   (default `.github/workflows`)
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

KEY = re.compile(r"^\s*(?:-\s+)?ref\s*:(.*)$")
TAG_INPUT = re.compile(r"\binputs\.[A-Za-z0-9_-]*tag[A-Za-z0-9_-]*", re.IGNORECASE)


def find_violations(source: str) -> list[tuple[int, str]]:
    """Return `(line number, line)` for every unqualified tag `ref:` in `source`."""
    violations: list[tuple[int, str]] = []
    for number, line in enumerate(source.splitlines(), start=1):
        if line.lstrip().startswith("#"):
            continue
        code = line.split(" #", 1)[0]
        match = KEY.match(code)
        if match is None:
            continue
        value = match.group(1)
        if TAG_INPUT.search(value) and "refs/tags/" not in value:
            violations.append((number, line))
    return violations


def main(argv: list[str]) -> int:
    root = Path(argv[1] if len(argv) > 1 else ".github/workflows")
    files = sorted([*root.glob("*.yml"), *root.glob("*.yaml")])
    if not files:
        print(f"no workflow files under {root}", file=sys.stderr)
        return 1
    failed = False
    for path in files:
        for number, line in find_violations(path.read_text(encoding="utf-8")):
            failed = True
            print(f"{path}:{number}: `ref:` reads a tag input without `refs/tags/`\n  {line.strip()}")
    if failed:
        print(
            "\nCheck a tag out as `ref: ${{ format('refs/tags/{0}', inputs.tag) }}`"
            "\n(or `inputs.tag && format('refs/tags/{0}', inputs.tag) || github.ref`),"
            "\nso that the ref can only name a tag.",
            file=sys.stderr,
        )
        return 1
    print(f"{len(files)} workflow files: every tag checkout names `refs/tags/`")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
