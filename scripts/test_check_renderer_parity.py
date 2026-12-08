#!/usr/bin/env python3
"""Tests for `check-renderer-parity.py`."""
from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

SCRIPTS_DIR = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "check_renderer_parity", SCRIPTS_DIR / "check-renderer-parity.py"
)
assert _spec is not None and _spec.loader is not None
mod = importlib.util.module_from_spec(_spec)
sys.modules["check_renderer_parity"] = mod
_spec.loader.exec_module(mod)


def tree(root: Path, fixtures: dict[str, str], consts: dict[str, str]) -> None:
    """Write a fake repository: `fixtures` maps renderer to the text of one input.cho."""
    for renderer in mod.RENDERERS:
        fixture = root / "crates" / renderer / "tests" / "fixtures" / "one"
        fixture.mkdir(parents=True)
        (fixture / "input.cho").write_text(fixtures.get(renderer, "{title: T}\n"), encoding="utf-8")
        src = root / "crates" / renderer / "src"
        src.mkdir(parents=True)
        (src / "lib.rs").write_text(consts.get(renderer, ""), encoding="utf-8")


COLUMNS = "const MAX_COLUMNS: u32 = 32;\n"


class ParityTest(unittest.TestCase):
    def setUp(self) -> None:
        self._known = mod.KNOWN_GAPS
        mod.KNOWN_GAPS = {r: frozenset() for r in mod.RENDERERS}

    def tearDown(self) -> None:
        mod.KNOWN_GAPS = self._known

    def problems(self, fixtures: dict[str, str], consts: dict[str, str]) -> list[str]:
        with TemporaryDirectory() as tmp:
            tree(Path(tmp), fixtures, consts)
            return mod.find_problems(Path(tmp))

    def agree(self) -> dict[str, str]:
        return {"render-html": COLUMNS, "render-pdf": COLUMNS}

    def test_every_renderer_tests_the_same_directives_then_nothing_is_reported(self) -> None:
        same = {r: "{title: T}\n{capo: 2}\n" for r in mod.RENDERERS}
        self.assertEqual(self.problems(same, self.agree()), [])

    def test_one_renderer_has_no_fixture_for_a_directive_then_it_is_reported(self) -> None:
        fx = {"render-text": "{title: T}\n", "render-html": "{title: T}\n{capo: 2}\n", "render-pdf": "{title: T}\n{capo: 2}\n"}
        got = self.problems(fx, self.agree())
        self.assertEqual(len(got), 1)
        self.assertIn("render-text", got[0])
        self.assertIn("capo", got[0])

    def test_a_short_form_and_its_long_form_are_the_same_directive_then_nothing_is_reported(self) -> None:
        fx = {"render-text": "{c: x}\n", "render-html": "{comment: x}\n", "render-pdf": "{comment: x}\n"}
        self.assertEqual(self.problems(fx, self.agree()), [])

    def test_a_section_end_without_its_start_in_another_renderer_then_nothing_is_reported(self) -> None:
        fx = {"render-text": "{start_of_verse}\n{end_of_verse}\n", "render-html": "{start_of_verse}\n", "render-pdf": "{sov}\n"}
        self.assertEqual(self.problems(fx, self.agree()), [])

    def test_a_known_gap_is_still_open_then_nothing_is_reported(self) -> None:
        mod.KNOWN_GAPS = {**mod.KNOWN_GAPS, "render-text": frozenset({"capo"})}
        fx = {"render-text": "{title: T}\n", "render-html": "{title: T}\n{capo: 2}\n", "render-pdf": "{title: T}\n{capo: 2}\n"}
        self.assertEqual(self.problems(fx, self.agree()), [])

    def test_a_known_gap_has_been_closed_then_the_entry_must_go(self) -> None:
        mod.KNOWN_GAPS = {**mod.KNOWN_GAPS, "render-text": frozenset({"capo"})}
        same = {r: "{capo: 2}\n" for r in mod.RENDERERS}
        got = self.problems(same, self.agree())
        self.assertEqual(len(got), 1)
        self.assertIn("remove it from KNOWN_GAPS", got[0])

    def test_two_renderers_clamp_columns_differently_then_it_is_reported(self) -> None:
        got = self.problems({}, {"render-html": COLUMNS, "render-pdf": "const MAX_COLUMNS: u32 = 64;\n"})
        self.assertEqual(len(got), 1)
        self.assertIn("MAX_COLUMNS", got[0])

    def test_a_renderer_does_not_define_a_shared_limit_then_it_is_reported(self) -> None:
        got = self.problems({}, {"render-html": COLUMNS})
        self.assertEqual(len(got), 1)
        self.assertIn("render-pdf", got[0])

    def test_a_limit_is_written_with_digit_separators_then_the_values_still_compare_equal(self) -> None:
        consts = {"render-html": "const MAX_COLUMNS: u32 = 3_2;\n", "render-pdf": COLUMNS}
        self.assertEqual(self.problems({}, consts), [])

    def test_a_limit_only_one_renderer_has_then_nothing_is_reported(self) -> None:
        consts = {**self.agree(), "render-pdf": COLUMNS + "const MAX_PAGES: usize = 10_000;\n"}
        self.assertEqual(self.problems({}, consts), [])


class LiveTreeTest(unittest.TestCase):
    def test_the_repository_renderers_agree_then_there_are_no_problems(self) -> None:
        self.assertEqual(mod.find_problems(SCRIPTS_DIR.parent), [])


if __name__ == "__main__":
    unittest.main()
