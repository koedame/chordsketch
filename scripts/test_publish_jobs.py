#!/usr/bin/env python3
"""Tests for the publish jobs of `python.yml` and `ruby.yml`.

The job that holds the OIDC token installs and checks nothing: it uploads
the files an earlier job recorded, after the checks ran in jobs without the
token. These tests pin that split, and run the recording and verifying steps
as the workflows write them.

Stdlib `unittest` only. Nothing here touches the network.
"""

from __future__ import annotations

import importlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS_DIR))

extract_step_run = importlib.import_module("_action_yml").extract_step_run

WORKFLOWS = SCRIPTS_DIR.parent / ".github" / "workflows"
INSTALLS_BUILDS_OR_CHECKS = ("pip install", "gem install", "check-publishable.py", "gem build", "gem-build", "cargo ", "stage-native-libs")


def job_block(workflow: str, job: str) -> str:
    """The text of one top-level job of `workflow`, without its comment lines."""
    match = re.search(rf"^  {re.escape(job)}:\n((?:    .*\n?|\n|  #.*\n)+)", (WORKFLOWS / workflow).read_text(), re.MULTILINE)
    assert match is not None, f"no job {job} in {workflow}"
    return "".join(line for line in match.group(1).splitlines(keepends=True) if not line.lstrip().startswith("#"))


class SplitTest(unittest.TestCase):
    def test_the_jobs_that_hold_the_id_token_install_and_check_nothing(self) -> None:
        for workflow in ("python.yml", "ruby.yml"):
            with self.subTest(workflow=workflow):
                block = job_block(workflow, "publish")
                self.assertIn("id-token: write", block)
                for command in INSTALLS_BUILDS_OR_CHECKS:
                    self.assertNotIn(command, block)

    def test_the_jobs_that_build_and_check_have_no_id_token_and_no_environment(self) -> None:
        for workflow, job in (("python.yml", "record-dists"), ("python.yml", "check-dists"), ("ruby.yml", "build-gem"), ("ruby.yml", "check-gem")):
            with self.subTest(workflow=workflow, job=job):
                block = job_block(workflow, job)
                self.assertNotIn("id-token", block)
                self.assertNotIn("environment:", block)

    def test_the_publish_jobs_wait_for_the_checks(self) -> None:
        python = job_block("python.yml", "publish")
        self.assertRegex(python, r"(?s)needs:\s*\[[^\]]*\brecord-dists\b[^\]]*\bcheck-dists\b")
        self.assertIn("needs: [build-gem, check-gem]", job_block("ruby.yml", "publish"))


@unittest.skipUnless(shutil.which("bash") and shutil.which("sha256sum"), "the steps use bash and sha256sum")
class RecordedFilesTest(unittest.TestCase):
    def step(self, workflow: str, job: str, name: str, cwd: Path, **env: str) -> subprocess.CompletedProcess[str]:
        script = extract_step_run(job_block(workflow, job), name)
        return subprocess.run(["bash", "-c", script], cwd=cwd, env={**os.environ, "LC_ALL": "C", **env}, capture_output=True, text=True)

    def recorded(self, record: tuple[str, str, str], output: str, cwd: Path) -> str:
        """The value the recording step writes to the output `output`."""
        with tempfile.NamedTemporaryFile("r") as handle:
            done = self.step(*record, cwd, GITHUB_OUTPUT=handle.name)
            self.assertEqual(done.returncode, 0, done.stderr)
            written = handle.read()
        single = re.fullmatch(rf"{output}=(.*)\n", written)
        if single:
            return single.group(1)
        multi = re.fullmatch(rf"{output}<<(\w+)\n(.*)\n\1\n", written, re.DOTALL)
        assert multi is not None, written
        return multi.group(2)

    def assert_only_the_recorded_files_pass(
        self, files: list[str], record: tuple[str, str, str], output: str, verify: list[tuple[str, str, str]], variable: str
    ) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch)
            for name in files:
                (out / name).write_text(f"built {name}")
            digests = self.recorded(record, output, out)
            for workflow, job, step in verify:
                with self.subTest(job=job, case="unchanged"):
                    done = self.step(workflow, job, step, out, **{variable: digests})
                    self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            changed, extra, first = out / files[-1], out / f"extra-{files[0]}", out / files[0]
            for case, alter, undo in (
                ("changed", lambda: changed.write_text("other"), lambda: changed.write_text(f"built {changed.name}")),
                ("added", lambda: extra.write_text("other"), extra.unlink),
                ("removed", first.unlink, lambda: first.write_text(f"built {first.name}")),
            ):
                alter()
                for workflow, job, step in verify:
                    with self.subTest(job=job, case=case):
                        self.assertNotEqual(self.step(workflow, job, step, out, **{variable: digests}).returncode, 0)
                undo()

    def test_python_uploads_only_the_recorded_distributions(self) -> None:
        self.assert_only_the_recorded_files_pass(
            ["chordsketch-1.0.0.tar.gz", "chordsketch-1.0.0-cp38-abi3-win_amd64.whl"],
            ("python.yml", "record-dists", "Record the digests"),
            "digests",
            [("python.yml", job, "Require the recorded distributions") for job in ("check-dists", "publish")],
            "DIGESTS",
        )

    def test_ruby_pushes_only_the_recorded_gem(self) -> None:
        self.assert_only_the_recorded_files_pass(
            ["chordsketch-1.0.0.gem"],
            ("ruby.yml", "build-gem", "Record the digest"),
            "digest",
            [("ruby.yml", job, "Require the recorded gem") for job in ("check-gem", "publish")],
            "DIGEST",
        )


if __name__ == "__main__":
    unittest.main()
