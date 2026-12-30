#!/usr/bin/env python3
"""Tests for how the composite GitHub Action chooses the CLI release.

Runs the `run:` body of the action's "Resolve ChordSketch version" step under
bash with the real `jq` and a `curl` that serves canned release listings.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import textwrap
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

SCRIPTS_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS_DIR))

from _action_yml import extract_step_run

ACTION_YML = SCRIPTS_DIR.parent / "packages" / "github-action" / "action.yml"


def _release(tag: str, *, draft: bool = False, prerelease: bool = False) -> dict:
    return {"tag_name": tag, "draft": draft, "prerelease": prerelease}


@unittest.skipUnless(shutil.which("bash") and shutil.which("jq"), "needs bash and jq")
class ResolveVersionTests(unittest.TestCase):
    def _resolve(self, version: str, pages: list[list[dict]], latest: str = "v9.9.9") -> tuple[int, str, str]:
        """Return `(exit code, resolved version, stderr)`."""
        script = extract_step_run(ACTION_YML.read_text(encoding="utf-8"), "Resolve ChordSketch version")
        with TemporaryDirectory() as td:
            root = Path(td)
            (root / "latest.json").write_text(json.dumps({"tag_name": latest}), encoding="utf-8")
            for number, page in enumerate(pages, start=1):
                (root / f"page{number}.json").write_text(json.dumps(page), encoding="utf-8")
            curl = root / "curl"
            curl.write_text(
                textwrap.dedent(
                    f"""\
                    #!/usr/bin/env bash
                    url="${{@: -1}}"
                    case "$url" in
                      */releases/latest) cat '{root}/latest.json' ;;
                      *) cat "{root}/page${{url##*&page=}}.json" ;;
                    esac
                    """
                ),
                encoding="utf-8",
            )
            curl.chmod(0o755)
            output = root / "github_output"
            output.write_text("", encoding="utf-8")
            result = subprocess.run(
                ["bash", "-c", script],
                env={
                    **os.environ,
                    "PATH": f"{root}{os.pathsep}{os.environ['PATH']}",
                    "INPUT_VERSION": version,
                    "GH_TOKEN": "x",
                    "GITHUB_OUTPUT": str(output),
                },
                capture_output=True,
                text=True,
            )
            written = output.read_text(encoding="utf-8").strip()
            return result.returncode, written.removeprefix("version="), result.stderr

    def test_when_a_newer_major_exists_the_series_stays_on_its_own_major(self) -> None:
        rc, version, err = self._resolve("v1", [[_release("v2.0.0"), _release("v1.4.0"), _release("v1.3.0")]])
        self.assertEqual((rc, version), (0, "v1.4.0"), err)

    def test_when_an_older_line_is_patched_after_a_newer_release_the_highest_version_wins(self) -> None:
        rc, version, err = self._resolve("v1", [[_release("v1.2.1"), _release("v1.10.0"), _release("v1.9.0")]])
        self.assertEqual((rc, version), (0, "v1.10.0"), err)

    def test_when_drafts_prereleases_and_desktop_releases_are_newer_they_are_ignored(self) -> None:
        releases = [
            _release("v0.14.0", draft=True),
            _release("v0.13.0-rc.1"),
            _release("v0.13.0", prerelease=True),
            _release("desktop-v0.15.0"),
            _release("v0.12.0"),
        ]
        rc, version, err = self._resolve("v0", [releases])
        self.assertEqual((rc, version), (0, "v0.12.0"), err)

    def test_when_the_series_is_only_on_the_second_page_it_is_found(self) -> None:
        first = [_release(f"desktop-v0.{n}.0") for n in range(100)]
        rc, version, err = self._resolve("v0", [first, [_release("v0.11.0")]])
        self.assertEqual((rc, version), (0, "v0.11.0"), err)

    def test_when_the_series_has_no_release_the_step_fails_instead_of_crossing_majors(self) -> None:
        rc, version, err = self._resolve("v1", [[_release("v2.0.0"), _release("v0.11.0")]])
        self.assertNotEqual(rc, 0)
        self.assertEqual(version, "")
        self.assertIn("No published ChordSketch release in the v1 series", err)

    def test_when_the_version_is_latest_the_latest_release_is_used(self) -> None:
        rc, version, err = self._resolve("latest", [], latest="v2.0.0")
        self.assertEqual((rc, version), (0, "v2.0.0"), err)

    def test_when_the_version_is_an_exact_tag_or_source_it_is_passed_through(self) -> None:
        for given in ("v0.11.0", "source"):
            with self.subTest(given=given):
                rc, version, err = self._resolve(given, [])
                self.assertEqual((rc, version), (0, given), err)

    def test_when_the_version_is_not_a_known_form_the_step_fails_without_using_it(self) -> None:
        for given in ("0.11.0", "v0.11", "../../v0.11.0", "desktop-v0.11.0", "v0.11.0\nX=1", ""):
            with self.subTest(given=given):
                rc, version, err = self._resolve(given, [])
                self.assertNotEqual(rc, 0)
                self.assertEqual(version, "")
                self.assertIn("Invalid version input", err)


if __name__ == "__main__":
    unittest.main()
