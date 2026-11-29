#!/usr/bin/env python3
"""CI guard: the text, HTML and PDF renderers are tested on the same directives
and share their input limits.

Two properties, both read from the files the renderers are built from:

1. Golden fixtures. The directives that appear in a renderer's
   `tests/fixtures/*/input.cho` are collected per renderer. A directive that
   some renderer's fixtures use and another's do not is a gap, and the gaps
   must equal `KNOWN_GAPS` exactly: a new gap fails (add the fixture), and a
   listed gap that has been closed fails too (remove it from the list).
2. Limits. A top-level `const NAME: ... = VALUE;` that two renderers both define
   must have the same value, and each constant in `SHARED_CONSTANTS` must be
   defined by every renderer named for it.

Usage: check-renderer-parity.py [REPO_ROOT]
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

RENDERERS = ("render-text", "render-html", "render-pdf")

# Directives some renderer's fixtures use and another's do not, as of this
# check. Close a gap by adding the fixture and deleting the entry.
KNOWN_GAPS: dict[str, frozenset[str]] = {
    "render-text": frozenset({"image", "start_of_svg", "tempo"}),
    "render-html": frozenset(),
    "render-pdf": frozenset({"image", "start_of_svg", "tempo"}),
}

# Limits every named renderer must define.
SHARED_CONSTANTS: dict[str, tuple[str, ...]] = {
    "MAX_COLUMNS": ("render-html", "render-pdf"),
}

# Short forms of the directives the fixtures may use, to their long names.
ALIASES = {
    "t": "title", "st": "subtitle", "c": "comment", "ci": "comment_italic",
    "cb": "comment_box", "soc": "start_of_chorus", "sov": "start_of_verse",
    "sob": "start_of_bridge", "sot": "start_of_tab", "sog": "start_of_grid",
    "np": "new_page", "npp": "new_physical_page", "colb": "column_break",
    "col": "columns",
}
DIRECTIVE = re.compile(r"\{\s*([A-Za-z_]+(?:-[A-Za-z_]+)*)\s*[:}\s]")
CONST = re.compile(r"^(?:pub(?:\([a-z]+\))?\s+)?const\s+([A-Z][A-Z0-9_]*)\s*:\s*[^=]+=\s*(.+?);\s*(?://.*)?$")


def directives(fixtures_dir: Path) -> set[str]:
    """Directive names used by the fixtures; `end_of_*` pairs with its `start_of_*`."""
    names: set[str] = set()
    for cho in fixtures_dir.glob("*/input.cho"):
        for match in DIRECTIVE.finditer(cho.read_text(encoding="utf-8")):
            name = match.group(1).lower().replace("-", "_")
            name = ALIASES.get(name, name)
            if not name.startswith("end_of_"):
                names.add(name)
    return names


def constants(source: str) -> dict[str, str]:
    """Top-level `const` items of a Rust file, as `{NAME: value text}`."""
    return {m.group(1): m.group(2).replace("_", "") for ln in source.splitlines() if (m := CONST.match(ln))}


def find_problems(root: Path) -> list[str]:
    problems: list[str] = []
    used = {r: directives(root / "crates" / r / "tests" / "fixtures") for r in RENDERERS}
    union = set().union(*used.values())
    for renderer in RENDERERS:
        gaps = frozenset(union - used[renderer])
        known = KNOWN_GAPS[renderer]
        for name in sorted(gaps - known):
            problems.append(f"{renderer}: no fixture uses `{name}`, which another renderer's fixtures do; add one")
        for name in sorted(known - gaps):
            problems.append(f"{renderer}: `{name}` is covered now; remove it from KNOWN_GAPS")
    defined = {
        r: constants((root / "crates" / r / "src" / "lib.rs").read_text(encoding="utf-8"))
        for r in RENDERERS
    }
    for name, owners in SHARED_CONSTANTS.items():
        for renderer in owners:
            if name not in defined[renderer]:
                problems.append(f"{renderer}: does not define `{name}`")
    names = {n for consts in defined.values() for n in consts}
    for name in sorted(names):
        values = {r: c[name] for r, c in defined.items() if name in c}
        if len(set(values.values())) > 1:
            shown = ", ".join(f"{r}={v}" for r, v in sorted(values.items()))
            problems.append(f"`{name}` differs between renderers: {shown}")
    return problems


def main(argv: list[str]) -> int:
    root = Path(argv[1]) if len(argv) > 1 else Path(__file__).resolve().parent.parent
    problems = find_problems(root)
    for problem in problems:
        print(problem)
    if problems:
        return 1
    print("renderers agree: directives covered by fixtures match the known gaps, shared limits are equal")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
