#!/usr/bin/env python3
"""Tests for `scripts/yank-old-versions.py`.

The script marks the older versions of every package of a release as
yanked (crates.io) or deprecated (npm). These tests pin the decisions a
registry would otherwise be the first to notice:

  1. Only versions older than the release are marked; a prerelease marks
     only older prereleases; the release and anything newer are left alone.
  2. A version the release's own dependencies still require is kept.
  3. A package whose release version the registry does not serve is left
     alone entirely.
  4. A token the registry rejects stops the run with an error that names
     the secret to renew; an ordinary failure is counted and the rest go on.
  5. Every package of the release manifest is covered.

Stdlib `unittest` only. Nothing here touches the network.
"""

from __future__ import annotations

import importlib.util
import io
import os
import subprocess
import sys
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS_DIR))

_spec = importlib.util.spec_from_file_location("yank_old_versions", SCRIPTS_DIR / "yank-old-versions.py")
assert _spec is not None and _spec.loader is not None
yank = importlib.util.module_from_spec(_spec)
sys.modules["yank_old_versions"] = yank
_spec.loader.exec_module(yank)

Package = yank.Package


class OlderVersionsTest(unittest.TestCase):
    def test_when_the_release_is_stable_only_older_versions_are_marked(self):
        got = yank.older_versions(["0.1.0", "0.9.0", "0.10.0", "0.10.1", "1.0.0"], "0.10.0")
        self.assertEqual(got, ["0.1.0", "0.9.0"])

    def test_when_versions_have_two_digits_they_sort_as_numbers(self):
        self.assertEqual(yank.older_versions(["0.9.0", "0.10.0", "0.2.0"], "0.11.0"), ["0.2.0", "0.9.0", "0.10.0"])

    def test_when_the_release_is_a_prerelease_stable_versions_are_not_marked(self):
        got = yank.older_versions(["0.9.0", "0.10.0-rc.1", "0.10.0-rc.2"], "0.10.0-rc.3")
        self.assertEqual(got, ["0.10.0-rc.1", "0.10.0-rc.2"])

    def test_when_a_prerelease_of_the_release_exists_it_is_older_than_the_release(self):
        self.assertEqual(yank.older_versions(["0.10.0-rc.1"], "0.10.0"), ["0.10.0-rc.1"])


class SatisfiesTest(unittest.TestCase):
    def test_when_the_requirement_is_a_bare_version_it_means_caret(self):
        self.assertTrue(yank.satisfies("0.10.2", "0.10.0"))
        self.assertFalse(yank.satisfies("0.9.0", "0.10.0"))
        self.assertFalse(yank.satisfies("0.11.0", "0.10.0"))

    def test_when_the_requirement_is_exact_only_that_version_matches(self):
        self.assertTrue(yank.satisfies("0.9.0", "=0.9.0"))
        self.assertFalse(yank.satisfies("0.9.1", "=0.9.0"))

    def test_when_the_requirement_is_a_range_both_ends_apply(self):
        self.assertTrue(yank.satisfies("0.9.5", ">=0.9.0, <0.10.0"))
        self.assertFalse(yank.satisfies("0.10.0", ">=0.9.0, <0.10.0"))

    def test_when_the_requirement_is_npm_caret_on_one_zero_the_minor_is_the_ceiling(self):
        self.assertTrue(yank.satisfies("0.9.1", "^0.9.0"))
        self.assertFalse(yank.satisfies("0.10.0", "^0.9.0"))

    def test_when_the_requirement_is_a_patch_wildcard_the_minor_is_pinned(self):
        self.assertTrue(yank.satisfies("1.2.7", "1.2.*"))
        self.assertFalse(yank.satisfies("1.3.0", "1.2.*"))
        self.assertFalse(yank.satisfies("1.1.9", "1.2.x"))
        self.assertTrue(yank.satisfies("1.9.0", "1.*"))
        self.assertFalse(yank.satisfies("2.0.0", "1.*"))
        self.assertTrue(yank.satisfies("1.5.0", ">=1.x"))

    def test_when_the_requirement_has_alternatives_any_one_may_match(self):
        self.assertTrue(yank.satisfies("1.2.0", "^0.9.0 || ^1.0.0"))

    def test_when_the_requirement_is_a_wildcard_every_release_matches_but_no_prerelease(self):
        self.assertTrue(yank.satisfies("3.4.5", "*"))
        self.assertFalse(yank.satisfies("3.4.5-rc.1", "*"))

    def test_when_the_form_is_unknown_it_refuses_rather_than_guesses(self):
        with self.assertRaises(ValueError):
            yank.satisfies("1.2.3", "1.0.0 - 2.0.0")
        with self.assertRaises(ValueError):
            yank.satisfies("1.2.3", "github:foo/bar")


def info_from(table):
    """`info(name, current, siblings)` backed by `{name: Package}`."""

    def info(name, current, siblings):
        package = table.get(name)
        if package is None or current not in package.versions:
            return None
        return package

    return info


class BuildPlanTest(unittest.TestCase):
    def test_when_a_package_has_older_unmarked_versions_they_are_planned_in_order(self):
        table = {"a": Package("a", {"0.9.0": False, "0.10.0": False, "0.8.0": False}, {})}
        plan, notes, skipped = yank.build_plan(["a"], "0.10.0", info_from(table))
        self.assertEqual(plan, [("a", "0.8.0"), ("a", "0.9.0")])
        self.assertEqual((notes, skipped), ([], []))

    def test_when_a_version_is_already_marked_it_is_not_planned_again(self):
        table = {"a": Package("a", {"0.8.0": True, "0.9.0": False, "0.10.0": False}, {})}
        plan, _, _ = yank.build_plan(["a"], "0.10.0", info_from(table))
        self.assertEqual(plan, [("a", "0.9.0")])

    def test_when_the_release_requires_an_older_version_of_a_sibling_that_version_is_kept(self):
        table = {
            "a": Package("a", {"0.9.0": False, "0.10.0": False}, {"b": ["=0.9.0"]}),
            "b": Package("b", {"0.9.0": False, "0.8.0": False, "0.10.0": False}, {}),
        }
        plan, notes, _ = yank.build_plan(["a", "b"], "0.10.0", info_from(table))
        self.assertEqual(sorted(plan), [("a", "0.9.0"), ("b", "0.8.0")])
        self.assertTrue(any("b 0.9.0: kept" in n and "a requires b =0.9.0" in n for n in notes))

    def test_when_the_registry_does_not_serve_the_release_the_package_is_left_alone(self):
        table = {
            "a": Package("a", {"0.9.0": False, "0.10.0": False}, {}),
            "b": Package("b", {"0.8.0": False, "0.9.0": False}, {}),
        }
        plan, notes, _ = yank.build_plan(["a", "b"], "0.10.0", info_from(table))
        self.assertEqual(plan, [("a", "0.9.0")])
        self.assertTrue(any(n.startswith("b: the registry does not serve 0.10.0") for n in notes))

    def test_when_a_requirement_cannot_be_read_the_package_is_left_alone(self):
        table = {
            "a": Package("a", {"0.9.0": False, "0.10.0": False}, {"b": ["1.0.0 - 2.0.0"]}),
            "b": Package("b", {"0.9.0": False, "0.10.0": False}, {}),
        }
        plan, notes, skipped = yank.build_plan(["a", "b"], "0.10.0", info_from(table))
        self.assertEqual(plan, [("a", "0.9.0")])
        self.assertEqual(skipped, ["b"])
        self.assertTrue(any("unsupported requirement" in n for n in notes))


class RetiredPlanTest(unittest.TestCase):
    RETIRED = {"old": "new"}

    def plan(self, successor_versions, old_versions, current="0.12.0"):
        table = {"new": Package("new", successor_versions, {})}
        return yank.build_retired_plan(self.RETIRED, current, info_from(table), lambda name: old_versions)

    def test_when_the_successor_is_served_every_older_unyanked_version_is_planned(self):
        plan, notes = self.plan({"0.12.0": False}, {"0.11.0": False, "0.10.0": False, "0.9.0": True})
        self.assertEqual(plan, [("old", "0.10.0"), ("old", "0.11.0")])
        self.assertEqual(notes, [])

    def test_when_the_successor_is_not_served_the_retired_crate_is_left_alone(self):
        plan, notes = self.plan({"0.11.0": False}, {"0.11.0": False})
        self.assertEqual(plan, [])
        self.assertTrue(notes[0].startswith("old: the registry does not serve new 0.12.0"))

    def test_when_an_earlier_release_is_run_again_the_retired_version_of_that_release_is_kept(self):
        plan, _ = self.plan({"0.11.0": False}, {"0.11.0": False, "0.10.0": False}, current="0.11.0")
        self.assertEqual(plan, [("old", "0.10.0")])

    def test_when_a_crate_is_retired_it_is_not_published_but_its_successor_is(self):
        names = yank.release_packages("crates-io")
        for retired, successor in yank.RETIRED_CRATES.items():
            self.assertNotIn(retired, names)
            self.assertIn(successor, names)


def result(code, out=""):
    return subprocess.CompletedProcess([], code, stdout=out, stderr="")


def run_mark(plan, runner, dry_run=False):
    out = io.StringIO()
    with redirect_stdout(out), mock.patch.dict(os.environ, {}, clear=False):
        code = yank.mark(plan, lambda n, v: ["tool", n, v], {}, "crates.io", "CARGO_YANK_TOKEN", dry_run, run=runner)
    return code, out.getvalue()


class MarkTest(unittest.TestCase):
    def test_when_every_call_succeeds_every_version_is_marked_and_the_step_passes(self):
        calls = []
        code, _ = run_mark([("a", "0.8.0"), ("a", "0.9.0")], lambda cmd, env: calls.append(cmd) or result(0))
        self.assertEqual((code, len(calls)), (0, 2))

    def test_when_it_is_a_dry_run_nothing_is_called(self):
        calls = []
        code, out = run_mark([("a", "0.8.0")], lambda cmd, env: calls.append(cmd) or result(0), dry_run=True)
        self.assertEqual((code, calls), (0, []))
        self.assertIn("would mark a 0.8.0", out)

    def test_when_the_token_is_rejected_the_run_stops_and_names_the_secret_to_renew(self):
        calls = []

        def runner(cmd, env):
            calls.append(cmd)
            return result(101, "the remote server responded with an error (status 403 Forbidden): must be logged in")

        code, out = run_mark([("a", "0.8.0"), ("a", "0.9.0")], runner)
        self.assertEqual((code, len(calls)), (1, 1))
        self.assertIn("::error::crates.io rejected CARGO_YANK_TOKEN", out)
        self.assertIn("The release itself is unaffected", out)

    def test_when_npm_refuses_for_two_factor_the_message_says_so_and_not_expired(self):
        npm_output = (
            "npm error code E403\n"
            "npm error 403 403 Forbidden - PUT https://registry.npmjs.org/-/package/chordsketch/dist-tags/latest - "
            "Two-factor authentication is required to publish this package but an automation token was specified\n"
            "npm error A complete log of this run can be found in: /home/runner/.npm/_logs/x.log\n"
        )
        code, out = run_mark([("a", "0.8.0"), ("a", "0.9.0")], lambda cmd, env: result(1, npm_output))
        self.assertEqual(code, 1)
        self.assertIn("Two-factor authentication is required", out)
        self.assertIn("Bypass 2FA", out)
        self.assertIn("Publishing access", out)
        self.assertNotIn("expired or revoked", out)
        self.assertNotIn("A complete log", out)

    def test_when_the_refusal_has_no_known_reason_the_message_quotes_it_without_claiming_expiry(self):
        code, out = run_mark([("a", "0.8.0")], lambda cmd, env: result(101, "status 403 Forbidden: must be logged in"))
        self.assertEqual(code, 1)
        self.assertIn("Registry said: status 403 Forbidden: must be logged in", out)
        self.assertNotIn("expired or revoked", out)

    def test_when_one_call_fails_for_another_reason_the_rest_still_run_and_the_step_fails(self):
        outcomes = iter([result(1, "network unreachable"), result(0)])
        code, out = run_mark([("a", "0.8.0"), ("a", "0.9.0")], lambda cmd, env: next(outcomes))
        self.assertEqual(code, 1)
        self.assertIn("could not mark a 0.8.0", out)
        self.assertIn("marked a 0.9.0", out)


class TokenTest(unittest.TestCase):
    def test_when_the_token_is_missing_the_step_fails_saying_which_secret_to_set(self):
        out = io.StringIO()
        with redirect_stdout(out), mock.patch.dict(os.environ, {}, clear=True):
            ok = yank.check_token("CARGO_REGISTRY_TOKEN", "CARGO_YANK_TOKEN", "crates.io", False)
        self.assertFalse(ok)
        self.assertIn("CARGO_YANK_TOKEN is not set", out.getvalue())

    def test_when_it_is_a_dry_run_no_token_is_needed(self):
        with mock.patch.dict(os.environ, {}, clear=True):
            self.assertTrue(yank.check_token("CARGO_REGISTRY_TOKEN", "CARGO_YANK_TOKEN", "crates.io", True))


class ManifestTest(unittest.TestCase):
    def test_when_a_package_is_published_with_the_release_it_is_covered(self):
        names = yank.release_packages("crates-io")
        self.assertIn("chordsketch", names)
        self.assertIn("chordsketch-chordpro", names)
        npm = yank.release_packages("npm")
        self.assertIn("@chordsketch/wasm", npm)
        self.assertIn("tree-sitter-chordpro", npm)


if __name__ == "__main__":
    unittest.main()
