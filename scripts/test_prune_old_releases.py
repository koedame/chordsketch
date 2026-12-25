#!/usr/bin/env python3
"""Tests for `prune-old-releases.py`.

Uses only `unittest` from stdlib. `gh` is replaced by a recording fake so
no test touches the network or deletes a real release.
"""

from __future__ import annotations

import importlib.util
import io
import json
import subprocess
import unittest
import urllib.error
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent

_spec = importlib.util.spec_from_file_location(
    "prune_old_releases", SCRIPTS_DIR / "prune-old-releases.py"
)
prune = importlib.util.module_from_spec(_spec)
assert _spec.loader is not None
_spec.loader.exec_module(prune)

LIBRARY = ["v0.1.0", "v0.2.2", "v0.8.0", "v0.9.0", "v0.10.0"]
DESKTOP = ["desktop-v0.3.0", "desktop-v0.8.0", "desktop-v0.9.0"]


CAUGHT_UP = "caught up"
WINGET_API = ["api", "repos/microsoft/winget-pkgs/contents/manifests/k/koedame/chordsketch"]


class FakeGh:
    def __init__(self, tags, fail_on=(), winget=CAUGHT_UP, winget_error=False):
        self.tags = tags
        self.fail_on = set(fail_on)
        self.winget = winget
        self.winget_error = winget_error
        self.deleted = []
        self.calls = []

    def __call__(self, args):
        self.calls.append(args)
        if args[:2] == WINGET_API:
            if self.winget_error:
                raise subprocess.CalledProcessError(1, "gh", stderr="gh: Bad Gateway (HTTP 502)")
            if self.winget is None:
                raise subprocess.CalledProcessError(1, "gh", stderr="gh: Not Found (HTTP 404)")
            versions = self.winget
            if versions == CAUGHT_UP:
                versions = [t[1:] for t in self.tags if t.startswith("v")]
            return json.dumps([{"name": v, "type": "dir"} for v in versions])
        if args[:2] == ["release", "list"]:
            return json.dumps([{"tagName": t} for t in self.tags])
        if args[:2] == ["release", "delete"]:
            if args[2] in self.fail_on:
                raise subprocess.CalledProcessError(1, "gh", stderr="boom")
            self.deleted.append(args[2])
            return ""
        raise AssertionError(f"unexpected gh call: {args}")


class FakeChocolatey:
    def __init__(self, published=CAUGHT_UP, pending=(), error=False):
        self.published = published
        self.pending = set(pending)
        self.error = error
        self.urls = []

    def __call__(self, url):
        self.urls.append(url)
        if self.error:
            raise urllib.error.HTTPError(url, 500, "Server Error", {}, None)
        asked = url.split("Version='")[1].split("'")[0]
        for version in [asked] if self.published == CAUGHT_UP else self.published:
            if version == asked:
                return "<entry><d:Published m:type='Edm.DateTime'>2026-12-01T00:00:00</d:Published></entry>"
        for version in self.pending:
            if f"Version='{version}'" in url:
                return "<entry><d:Published m:type='Edm.DateTime'>1900-01-01T00:00:00</d:Published></entry>"
        raise urllib.error.HTTPError(url, 404, "Not Found", {}, None)


def run(argv, gh, fetch=None):
    out, err = io.StringIO(), io.StringIO()
    with redirect_stdout(out), redirect_stderr(err):
        code = prune.main(argv, gh=gh, fetch=fetch or FakeChocolatey())
    return code, out.getvalue(), err.getvalue()


class PlanTest(unittest.TestCase):
    def test_when_a_newer_release_is_published_every_older_release_of_the_family_is_stale(self):
        stale, reason = prune.plan(LIBRARY + DESKTOP + ["beta-channel"], "v0.10.0")
        self.assertIsNone(reason)
        self.assertEqual(stale, ["v0.1.0", "v0.2.2", "v0.8.0", "v0.9.0"])

    def test_when_versions_are_compared_they_are_compared_as_numbers_not_strings(self):
        stale, _ = prune.plan(["v0.9.0", "v0.10.0", "v0.2.0"], "v0.10.0")
        self.assertEqual(stale, ["v0.2.0", "v0.9.0"])

    def test_when_a_desktop_release_is_published_library_releases_are_not_stale(self):
        stale, _ = prune.plan(LIBRARY + DESKTOP, "desktop-v0.9.0")
        self.assertEqual(stale, ["desktop-v0.3.0", "desktop-v0.8.0"])

    def test_when_a_library_release_is_published_desktop_releases_are_not_stale(self):
        stale, _ = prune.plan(LIBRARY + DESKTOP, "v0.10.0")
        self.assertFalse([t for t in stale if t.startswith("desktop-")])

    def test_when_planning_the_published_release_itself_is_never_stale(self):
        stale, _ = prune.plan(LIBRARY, "v0.10.0")
        self.assertNotIn("v0.10.0", stale)

    def test_when_a_newer_release_already_exists_nothing_is_stale_and_a_reason_is_given(self):
        stale, reason = prune.plan(LIBRARY, "v0.8.0")
        self.assertEqual(stale, [])
        self.assertIn("v0.10.0", reason)

    def test_when_the_published_release_does_not_exist_planning_fails(self):
        with self.assertRaises(ValueError):
            prune.plan(LIBRARY, "v0.11.0")

    def test_when_the_given_name_is_not_a_release_tag_planning_fails(self):
        with self.assertRaises(ValueError):
            prune.plan(LIBRARY + ["beta-channel"], "beta-channel")

    def test_when_a_tag_is_not_shaped_like_a_version_it_is_never_stale(self):
        stale, _ = prune.plan(["v0.9.0", "v0.10.0", "vNEXT", "v1", "latest"], "v0.10.0")
        self.assertEqual(stale, ["v0.9.0"])

    def test_when_a_stable_release_is_published_older_prereleases_are_stale_too(self):
        stale, _ = prune.plan(["v0.9.0-rc.1", "v0.9.0-rc.2", "v0.8.0", "v0.9.0"], "v0.9.0")
        self.assertEqual(stale, ["v0.8.0", "v0.9.0-rc.1", "v0.9.0-rc.2"])

    def test_when_a_prerelease_is_published_the_newest_stable_release_is_kept(self):
        stale, _ = prune.plan(["v0.8.0", "v0.10.0-rc.1", "v0.10.0-rc.2", "v0.9.0"], "v0.10.0-rc.2")
        self.assertEqual(stale, ["v0.10.0-rc.1"])

    def test_when_prereleases_are_compared_numeric_identifiers_compare_as_numbers(self):
        stale, reason = prune.plan(["v0.10.0-rc.9", "v0.10.0-rc.10"], "v0.10.0-rc.9")
        self.assertEqual(stale, [])
        self.assertIn("v0.10.0-rc.10", reason)


class MainTest(unittest.TestCase):
    def test_when_dry_run_is_set_nothing_is_deleted_and_the_plan_is_printed(self):
        gh = FakeGh(LIBRARY + DESKTOP)
        code, out, _ = run(["--tag", "v0.10.0", "--dry-run"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(gh.deleted, [])
        self.assertIn("would delete release v0.9.0", out)

    def test_when_run_normally_only_older_releases_of_the_family_are_deleted(self):
        gh = FakeGh(LIBRARY + DESKTOP + ["beta-channel"])
        code, _, _ = run(["--tag", "v0.10.0"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(sorted(gh.deleted), ["v0.1.0", "v0.2.2", "v0.8.0", "v0.9.0"])

    def test_when_deleting_the_git_tag_is_not_cleaned_up(self):
        gh = FakeGh(LIBRARY)
        run(["--tag", "v0.10.0"], gh)
        deletes = [c for c in gh.calls if c[:2] == ["release", "delete"]]
        self.assertTrue(deletes)
        for call in deletes:
            self.assertNotIn("--cleanup-tag", call)
            self.assertIn("--yes", call)

    def test_when_the_given_release_is_not_the_newest_nothing_is_deleted_and_it_succeeds(self):
        gh = FakeGh(LIBRARY)
        code, out, _ = run(["--tag", "v0.8.0"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(gh.deleted, [])
        self.assertIn("Nothing deleted", out)

    def test_when_the_published_release_is_missing_nothing_is_deleted_and_it_fails(self):
        gh = FakeGh(LIBRARY)
        code, _, err = run(["--tag", "v0.11.0"], gh)
        self.assertEqual(code, 1)
        self.assertEqual(gh.deleted, [])
        self.assertIn("does not exist", err)

    def test_when_one_deletion_fails_the_rest_are_deleted_and_the_run_fails(self):
        gh = FakeGh(LIBRARY, fail_on={"v0.8.0"})
        code, _, err = run(["--tag", "v0.10.0"], gh)
        self.assertEqual(code, 1)
        self.assertEqual(sorted(gh.deleted), ["v0.1.0", "v0.2.2", "v0.9.0"])
        self.assertIn("v0.8.0", err)

    def test_when_nothing_is_older_nothing_is_deleted_and_it_succeeds(self):
        gh = FakeGh(["v0.10.0"])
        code, _, _ = run(["--tag", "v0.10.0"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(gh.deleted, [])


NEXT = ["v0.9.0", "v0.10.0", "v0.11.0"]


class StillDistributedTest(unittest.TestCase):
    def test_when_winget_still_serves_the_previous_release_it_is_not_deleted(self):
        gh = FakeGh(NEXT, winget=["0.9.0", "0.10.0"])
        code, out, _ = run(["--tag", "v0.11.0"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(gh.deleted, ["v0.9.0"])
        self.assertIn("v0.10.0", out)
        self.assertIn("winget", out)

    def test_when_winget_serves_the_published_release_every_older_release_is_deleted(self):
        gh = FakeGh(NEXT, winget=["0.9.0", "0.10.0", "0.11.0"])
        code, _, _ = run(["--tag", "v0.11.0"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(sorted(gh.deleted), ["v0.10.0", "v0.9.0"])

    def test_when_winget_versions_are_compared_they_are_compared_as_numbers(self):
        gh = FakeGh(["v0.2.0", "v0.9.0", "v0.10.0", "v0.11.0"], winget=["0.2.0", "0.9.0", "0.10.0"])
        run(["--tag", "v0.11.0"], gh)
        self.assertEqual(sorted(gh.deleted), ["v0.2.0", "v0.9.0"])

    def test_when_winget_serves_a_version_older_than_every_release_all_of_them_are_kept(self):
        gh = FakeGh(["v0.10.0", "v0.11.0"], winget=["0.8.0"])
        run(["--tag", "v0.11.0"], gh)
        self.assertEqual(gh.deleted, [])

    def test_when_winget_skipped_a_release_that_release_is_kept_until_winget_moves_past_it(self):
        gh = FakeGh(["v0.8.0", *NEXT], winget=["0.8.0", "0.9.0"])
        run(["--tag", "v0.11.0"], gh)
        self.assertEqual(gh.deleted, ["v0.8.0"])

    def test_when_winget_serves_no_version_yet_every_release_is_kept(self):
        gh = FakeGh(NEXT, winget=None)
        code, _, _ = run(["--tag", "v0.11.0"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(gh.deleted, [])

    def test_when_winget_cannot_be_asked_nothing_is_deleted_and_it_fails(self):
        gh = FakeGh(NEXT, winget_error=True)
        code, _, err = run(["--tag", "v0.11.0"], gh)
        self.assertEqual(code, 1)
        self.assertEqual(gh.deleted, [])
        self.assertIn("winget", err)

    def test_when_chocolatey_has_not_published_the_new_release_the_previous_one_is_kept(self):
        gh = FakeGh(NEXT, winget=["0.11.0"])
        choco = FakeChocolatey(published=["0.9.0", "0.10.0"], pending=["0.11.0"])
        code, out, _ = run(["--tag", "v0.11.0"], gh, choco)
        self.assertEqual(code, 0)
        self.assertEqual(gh.deleted, ["v0.9.0"])
        self.assertIn("Chocolatey", out)

    def test_when_chocolatey_has_not_got_the_new_release_at_all_the_previous_one_is_kept(self):
        gh = FakeGh(NEXT, winget=["0.11.0"])
        choco = FakeChocolatey(published=["0.9.0", "0.10.0"])
        run(["--tag", "v0.11.0"], gh, choco)
        self.assertEqual(gh.deleted, ["v0.9.0"])

    def test_when_chocolatey_published_the_new_release_older_published_versions_are_not_kept(self):
        gh = FakeGh(NEXT, winget=["0.11.0"])
        choco = FakeChocolatey(published=["0.9.0", "0.10.0", "0.11.0"])
        run(["--tag", "v0.11.0"], gh, choco)
        self.assertEqual(sorted(gh.deleted), ["v0.10.0", "v0.9.0"])

    def test_when_two_versions_wait_for_chocolatey_the_older_waiting_one_is_kept_too(self):
        gh = FakeGh(["v0.8.0", *NEXT], winget=["0.11.0"])
        choco = FakeChocolatey(published=["0.8.0", "0.9.0"], pending=["0.10.0", "0.11.0"])
        run(["--tag", "v0.11.0"], gh, choco)
        self.assertEqual(gh.deleted, ["v0.8.0"])

    def test_when_every_existing_release_waits_for_chocolatey_none_is_deleted(self):
        gh = FakeGh(["v0.10.0", "v0.11.0"], winget=["0.11.0"])
        choco = FakeChocolatey(published=[], pending=["0.10.0", "0.11.0"])
        run(["--tag", "v0.11.0"], gh, choco)
        self.assertEqual(gh.deleted, [])

    def test_when_winget_and_chocolatey_serve_different_releases_both_are_kept(self):
        gh = FakeGh(["v0.8.0", "v0.9.0", "v0.10.0", "v0.11.0"], winget=["0.10.0"])
        choco = FakeChocolatey(published=["0.9.0"], pending=["0.10.0", "0.11.0"])
        run(["--tag", "v0.11.0"], gh, choco)
        self.assertEqual(gh.deleted, ["v0.8.0"])

    def test_when_chocolatey_cannot_be_asked_nothing_is_deleted_and_it_fails(self):
        gh = FakeGh(NEXT, winget=["0.11.0"])
        code, _, err = run(["--tag", "v0.11.0"], gh, FakeChocolatey(error=True))
        self.assertEqual(code, 1)
        self.assertEqual(gh.deleted, [])
        self.assertIn("Chocolatey", err)

    def test_when_a_dry_run_keeps_a_release_the_plan_says_why(self):
        gh = FakeGh(NEXT, winget=["0.10.0"])
        code, out, _ = run(["--tag", "v0.11.0", "--dry-run"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(gh.deleted, [])
        self.assertIn("would keep release v0.10.0", out)
        self.assertIn("would delete release v0.9.0", out)

    def test_when_the_desktop_family_is_pruned_no_channel_is_asked(self):
        gh = FakeGh(DESKTOP)
        choco = FakeChocolatey()
        code, _, _ = run(["--tag", "desktop-v0.9.0"], gh, choco)
        self.assertEqual(code, 0)
        self.assertEqual(sorted(gh.deleted), ["desktop-v0.3.0", "desktop-v0.8.0"])
        self.assertNotIn(WINGET_API, [c[:2] for c in gh.calls])
        self.assertEqual(choco.urls, [])

    def test_when_nothing_is_stale_no_channel_is_asked(self):
        gh = FakeGh(["v0.10.0"])
        choco = FakeChocolatey()
        run(["--tag", "v0.10.0"], gh, choco)
        self.assertNotIn(WINGET_API, [c[:2] for c in gh.calls])
        self.assertEqual(choco.urls, [])


class LatestOfTest(unittest.TestCase):
    def test_when_the_newest_release_of_a_family_is_asked_for_it_is_the_one_kept(self):
        gh = FakeGh(LIBRARY + DESKTOP + ["beta-channel"])
        code, _, _ = run(["--latest-of", "library"], gh)
        self.assertEqual(code, 0)
        self.assertEqual(sorted(gh.deleted), ["v0.1.0", "v0.2.2", "v0.8.0", "v0.9.0"])

    def test_when_the_newest_desktop_release_is_asked_for_library_releases_are_untouched(self):
        gh = FakeGh(LIBRARY + DESKTOP)
        run(["--latest-of", "desktop"], gh)
        self.assertEqual(sorted(gh.deleted), ["desktop-v0.3.0", "desktop-v0.8.0"])

    def test_when_a_release_kept_for_winget_has_since_been_superseded_it_is_deleted(self):
        gh = FakeGh(["v0.10.0", "v0.11.0"], winget=["0.11.0"])
        run(["--latest-of", "library"], gh)
        self.assertEqual(gh.deleted, ["v0.10.0"])

    def test_when_a_release_kept_for_winget_is_still_served_a_later_run_keeps_it_again(self):
        gh = FakeGh(["v0.10.0", "v0.11.0"], winget=["0.10.0"])
        run(["--latest-of", "library"], gh)
        self.assertEqual(gh.deleted, [])

    def test_when_the_family_has_no_release_the_run_fails(self):
        gh = FakeGh(DESKTOP)
        code, _, err = run(["--latest-of", "library"], gh)
        self.assertEqual(code, 1)
        self.assertEqual(gh.deleted, [])
        self.assertIn("no release", err)

    def test_when_both_a_tag_and_a_family_are_given_the_arguments_are_refused(self):
        with self.assertRaises(SystemExit):
            run(["--tag", "v0.10.0", "--latest-of", "library"], FakeGh(LIBRARY))


if __name__ == "__main__":
    unittest.main()
