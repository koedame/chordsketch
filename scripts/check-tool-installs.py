#!/usr/bin/env python3
"""Fail when a workflow installs a tool from a registry without naming its version.

A bare `cargo install cross` or `npm install -g @napi-rs/cli` takes whatever
release the registry serves on the day of the run. In a job whose output is
published, that puts the newest upload of a third-party package between the
reviewed source and the shipped artifact. Every such install names one
version, or installs from a lockfile instead.

Checked in `.github/workflows/*.yml` / `*.yaml` and
`.github/actions/*/action.yml` / `action.yaml`, one shell command at a time
(lines ending in `\\` are joined):

- `cargo install <crate>` needs `--version` (or installs `--path` / `--git`
  with `--rev`)
- `npm install -g <pkg>` needs `<pkg>@<version>` for every package
- `pip install <pkg>` needs `<pkg>==<version>` for every package, unless it
  reads `-r <file>` or installs with `--no-index`
- `gem install <gem>` needs `<gem>:<version>` for every gem, or `-v`

A command that has to take the registry's newest release on purpose (a smoke
test of the published install command) carries the shell comment
`# unpinned-install: <reason>` on the line directly above it.

Usage: check-tool-installs.py [GITHUB_DIR]   (default `.github`)
"""
from __future__ import annotations

import re
import shlex
import sys
from pathlib import Path

EXEMPT = re.compile(r"^\s*#\s*unpinned-install:\s*\S")
CARGO = re.compile(r"\bcargo\s+(?:\+\S+\s+)?install\b(.*)$")
NPM = re.compile(r"\bnpm\s+(?:install|i|add)\b(.*)$")
PIP = re.compile(r"\bpip3?\s+install\b(.*)$")
GEM = re.compile(r"\bgem\s+install\b(.*)$")
VERSIONED_NPM = re.compile(r"^(?:@[^/@\s]+/)?[^/@\s]+@\d")
VERSIONED_GEM = re.compile(r"^[^:\s]+:\d")
# Flags that take a value, so the next word is not a package.
NPM_VALUE_FLAGS = {"--prefix", "--registry", "--cache", "--userconfig", "-C"}
PIP_VALUE_FLAGS = {"-r", "--requirement", "-c", "--constraint", "--find-links", "-f", "-i",
                   "--index-url", "--extra-index-url", "-t", "--target", "--prefix", "--root"}
GEM_VALUE_FLAGS = {"-i", "--install-dir", "-n", "--bindir", "--source", "-s", "--platform"}


def _words(rest: str) -> list[str]:
    rest = re.split(r"\s(?:&&|\|\||;|\|)\s|\s#", rest, maxsplit=1)[0]
    try:
        return shlex.split(rest)
    except ValueError:
        return rest.split()


def _packages(words: list[str], value_flags: set[str]) -> list[str]:
    packages: list[str] = []
    skip = False
    for word in words:
        if skip:
            skip = False
            continue
        if word.startswith("-"):
            if word in value_flags:
                skip = True
            continue
        packages.append(word)
    return packages


def problem(command: str) -> str | None:
    """Return why `command` installs an unversioned tool, or None."""
    if match := CARGO.search(command):
        words = _words(match.group(1))
        if not words or "--path" in words:
            return None
        if "--git" in words:
            return None if "--rev" in words else "`cargo install --git` without `--rev`"
        if "--version" in words or "--vers" in words or any(w.startswith(("--version=", "--vers=")) for w in words):
            return None
        return "`cargo install` without `--version`"
    if match := NPM.search(command):
        words = _words(match.group(1))
        if "-g" not in words and "--global" not in words:
            return None
        loose = [p for p in _packages(words, NPM_VALUE_FLAGS) if not VERSIONED_NPM.match(p)]
        return f"`npm install -g` without a version for {', '.join(loose)}" if loose else None
    if match := PIP.search(command):
        words = _words(match.group(1))
        if "--no-index" in words or "-r" in words or "--requirement" in words:
            return None
        loose = [p for p in _packages(words, PIP_VALUE_FLAGS)
                 if "==" not in p and not p.startswith((".", "/")) and not p.endswith((".whl", ".tar.gz"))]
        return f"`pip install` without `==` for {', '.join(loose)}" if loose else None
    if match := GEM.search(command):
        words = _words(match.group(1))
        if "-v" in words or "--version" in words:
            return None
        loose = [p for p in _packages(words, GEM_VALUE_FLAGS) if not VERSIONED_GEM.match(p)]
        return f"`gem install` without a version for {', '.join(loose)}" if loose else None
    return None


def find_violations(source: str) -> list[tuple[int, str]]:
    """Return `(line number, reason)` for every unversioned install in `source`."""
    violations: list[tuple[int, str]] = []
    lines = source.splitlines()
    index = 0
    previous = ""
    while index < len(lines):
        start = index
        command = lines[index]
        while command.rstrip().endswith("\\") and index + 1 < len(lines):
            index += 1
            command = command.rstrip()[:-1] + " " + lines[index]
        index += 1
        stripped = command.lstrip()
        exempt = EXEMPT.match(previous) is not None
        previous = lines[start]
        if stripped.startswith("#") or re.match(r"(?:-\s+)?name\s*:", stripped):
            continue
        reason = problem(command)
        if reason and not exempt:
            violations.append((start + 1, reason))
    return violations


def main(argv: list[str]) -> int:
    root = Path(argv[1] if len(argv) > 1 else ".github")
    files = sorted([
        *(root / "workflows").glob("*.yml"), *(root / "workflows").glob("*.yaml"),
        *(root / "actions").glob("*/action.yml"), *(root / "actions").glob("*/action.yaml"),
    ])
    if not files:
        print(f"no workflow or action files under {root}", file=sys.stderr)
        return 1
    failed = False
    for path in files:
        for number, reason in find_violations(path.read_text(encoding="utf-8")):
            failed = True
            print(f"{path}:{number}: {reason}")
    if failed:
        print(
            "\nName one version (`cargo install <crate> --version X --locked`,"
            "\n`npm install -g <pkg>@X`, `pip install <pkg>==X`, `gem install <gem>:X`),"
            "\nor install from a lockfile. A smoke test of the published install command"
            "\ngoes on with `# unpinned-install: <reason>` on the line above it.",
            file=sys.stderr,
        )
        return 1
    print(f"{len(files)} workflow and action files: every registry install names a version")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
