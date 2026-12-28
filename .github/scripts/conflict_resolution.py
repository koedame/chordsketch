#!/usr/bin/env python3
"""Hand a conflict resolution from one job of `resolve-conflicts.yml` to the next.

The job that runs Claude cannot push. It leaves the rebased commit in a git
bundle, and the pull request branch moves to it only after another job has
compiled it.

Usage:
    conflict_resolution.py export ORIGINAL_HEAD BUNDLE
        Print what became of the rebase: `resolved`, `unchanged` or
        `unfinished`. When it is `resolved`, write HEAD to BUNDLE.
    conflict_resolution.py check ORIGINAL_HEAD RESOLVED MAIN
        Exit 1 unless the compile check covers the resolution: RESOLVED is
        rebased onto a newer MAIN, and every file in which it differs from an
        automatic merge is one that the compile check reads (or has nothing to
        compile).
"""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path, PurePosixPath

BUNDLE_REF = "refs/heads/conflict-resolution"

# The directories whose Rust sources and manifests `cargo check` in
# `resolve-conflicts.yml` compiles.
COMPILED_ROOTS = ("crates/", "tests/property/")


def git(*args: str, allow: tuple[int, ...] = (0,)) -> str:
    result = subprocess.run(["git", *args], capture_output=True, text=True)
    if result.returncode not in allow:
        sys.exit(f"git {' '.join(args)} failed ({result.returncode}): {result.stderr.strip()}")
    return result.stdout.strip()


def export(original: str, bundle: str) -> str:
    """Write the rebased HEAD to `bundle` and say what became of the rebase."""
    git_dir = Path(git("rev-parse", "--absolute-git-dir"))
    if (git_dir / "rebase-merge").exists() or (git_dir / "rebase-apply").exists():
        return "unfinished"
    if git("rev-parse", "HEAD") == original:
        return "unchanged"
    git("update-ref", BUNDLE_REF, "HEAD")
    git("bundle", "create", bundle, BUNDLE_REF, "^refs/remotes/origin/main")
    return "resolved"


def is_compile_checked(path: str) -> bool:
    """Whether a hand-made change to `path` cannot leave the build broken unseen."""
    name = PurePosixPath(path).name
    if name.endswith(".md") or path in ("Cargo.toml", "Cargo.lock"):
        return True
    # Fuzz targets are workspaces of their own.
    if not path.startswith(COMPILED_ROOTS) or "/fuzz/" in path:
        return False
    return name.endswith(".rs") or name == "Cargo.toml"


def check(original: str, resolved: str, main: str) -> list[str]:
    """Return why the resolution must not be published; empty when it may."""
    base = git("merge-base", resolved, main)
    if base == git("merge-base", original, main):
        return ["the commit is not rebased onto a newer main"]
    # The tree an automatic merge gives, conflict markers included (exit 1).
    # Whatever differs from it was written by hand.
    merged = git("merge-tree", "--write-tree", base, original, allow=(0, 1)).splitlines()[0]
    changed = git("diff", "--name-only", "--no-renames", "-z", merged, resolved).split("\0")
    return [f"not covered by the compile check: {path}" for path in changed if path and not is_compile_checked(path)]


def main(argv: list[str]) -> int:
    if len(argv) == 3 and argv[0] == "export":
        print(export(argv[1], argv[2]))
        return 0
    if len(argv) == 4 and argv[0] == "check":
        problems = check(argv[1], argv[2], argv[3])
        for problem in problems:
            print(f"::error::{problem}")
        return 1 if problems else 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
