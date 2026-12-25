#!/usr/bin/env python3
"""Compare the public API of every published library crate with its last release.

Runs `cargo semver-checks` for each crate `_publish_checks.CRATES` lists that
has a library target, against the version on crates.io, and looks for breaking
changes only (`--release-type minor`: an addition is never reported).

What a breaking change does depends on the version in the workspace:

- `0.x` may break compatibility in any release, so a breaking change is
  reported, as a warning on the run, and the check passes.
- From `1.0.0` a breaking change needs a new major version, so the check fails
  until the workspace version is raised to one.

A crate that is not on crates.io yet has nothing to be compared with and is
listed as skipped. Any other failure of the tool fails the check: an API that
could not be compared is not known to be compatible.

Usage: public_api_compat.py
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
import urllib.error
import urllib.request
from collections.abc import Callable
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from _publish_checks import CRATES, REPO_ROOT  # noqa: E402

BREAKING = 100

Runner = Callable[[list[str]], int]


def run(command: list[str]) -> int:
    return subprocess.run(command, cwd=REPO_ROOT, check=False).returncode


def library_versions() -> dict[str, str]:
    metadata = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            cwd=REPO_ROOT, check=True, capture_output=True, text=True,
        ).stdout
    )
    return {
        package["name"]: package["version"]
        for package in metadata["packages"]
        if package["name"] in CRATES and any("lib" in target["kind"] for target in package["targets"])
    }


def index_url(crate: str) -> str:
    return f"https://index.crates.io/{crate[:2]}/{crate[2:4]}/{crate}"


def is_published(crate: str) -> bool:
    try:
        with urllib.request.urlopen(index_url(crate), timeout=30):
            return True
    except urllib.error.HTTPError as error:
        if error.code in (404, 410):
            return False
        raise


def compare(crate: str, runner: Runner = run) -> bool:
    """Return whether `crate` breaks its last release; raise when that is not known."""
    code = runner(["cargo", "semver-checks", "--package", crate, "--release-type", "minor"])
    if code not in (0, BREAKING):
        raise RuntimeError(f"cargo semver-checks could not compare {crate} (exit {code})")
    return code == BREAKING


def allowed(crate: str, version: str, runner: Runner = run) -> bool:
    """Return whether `version` may carry a breaking change to `crate`."""
    if version.startswith("0."):
        return True
    return runner(["cargo", "semver-checks", "--package", crate]) == 0


def report(lines: list[str]) -> None:
    text = "\n".join(lines)
    print(text)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(text + "\n")


def check(versions: dict[str, str], published: Callable[[str], bool] = is_published, runner: Runner = run) -> int:
    lines, failed = ["## Public API against the last release", ""], False
    for crate, version in versions.items():
        if not published(crate):
            lines.append(f"- {crate}: skipped, not on crates.io yet")
        elif not compare(crate, runner):
            lines.append(f"- {crate}: compatible")
        elif allowed(crate, version, runner):
            lines.append(f"- {crate}: breaking change, allowed in {version}")
            print(f"::warning::{crate} breaks the API of its last release; name it as Breaking in the CHANGELOG")
        else:
            lines.append(f"- {crate}: breaking change, and {version} is not a new major version")
            failed = True
    report(lines)
    return 1 if failed else 0


def main() -> int:
    versions = library_versions()
    if not versions:
        print("no published library crate found in the workspace", file=sys.stderr)
        return 1
    try:
        return check(versions)
    except (RuntimeError, urllib.error.URLError) as error:
        print(f"::error::{error}")
        return 1


if __name__ == "__main__":
    sys.exit(main())
