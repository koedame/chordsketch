#!/usr/bin/env python3
"""Tests for the jobs that publish from this repository's workflows.

A job that can publish (an environment with its secrets, the OIDC token, or a
write token) installs, builds and checks nothing: it sends the files an earlier
job recorded, after they were built and checked in jobs without those rights.
These tests pin that split, and run the recording and verifying steps as the
workflows write them.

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
from typing import NamedTuple

SCRIPTS_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS_DIR))

_action_yml = importlib.import_module("_action_yml")
extract_step_run = _action_yml.extract_step_run
iter_step_runs = _action_yml.iter_step_runs

WORKFLOWS = SCRIPTS_DIR.parent / ".github" / "workflows"
VSCE_SETUP = SCRIPTS_DIR.parent / ".github" / "actions" / "vscode-extension-publish-setup" / "action.yml"
INSTALLS_BUILDS_OR_CHECKS = (
    "pip install",
    "gem install",
    "npm ci",
    "npm install",
    "check-publishable.py",
    "gem build",
    "gem-build",
    "cargo ",
    "stage-native-libs",
    "stage-release-tarballs.sh",
    "gradle-retry.py",
    "gradlew",
    "snapcraft --destructive-mode",
    "makepkg",
    "prepare.py",
    "third-party-licenses.py",
)
# `GITHUB_TOKEN` carries only what `permissions` grants; every other secret is a credential.
RIGHTS_TO_PUBLISH = (r"id-token", r"environment:", r": write\b", r"secrets\.(?!GITHUB_TOKEN\b)")


class Split(NamedTuple):
    workflow: str
    publish: str
    # What lets `publish` publish.
    holds: str
    # The jobs that make and check what `publish` sends.
    builders: tuple[str, ...]


SPLITS = (
    Split("python.yml", "publish", "id-token: write", ("record-dists", "check-dists")),
    Split("ruby.yml", "publish", "id-token: write", ("build-gem", "check-gem")),
    Split("napi.yml", "upload-release-tarballs", "id-token: write", ("stage-release-tarballs", "check-release-tarballs")),
    Split("kotlin.yml", "publish", "name: maven-central", ("package",)),
    Split("post-release.yml", "update-snap", "environment: snap-store", ("build-snap",)),
    Split("post-release.yml", "update-aur", "environment: aur", ("generate-aur",)),
    Split("desktop-release.yml", "update-flathub", "environment: flathub", ("flathub-files",)),
    Split("dependabot-licenses.yml", "push", "contents: write", ("regenerate",)),
    Split("coverage.yml", "upload", "id-token: write", ("measure",)),
)


def job_block(workflow: str, job: str) -> str:
    """The text of one top-level job of `workflow`, without its comment lines."""
    match = re.search(rf"^  {re.escape(job)}:\n((?:    .*\n?|\n|  #.*\n)+)", (WORKFLOWS / workflow).read_text(), re.MULTILINE)
    assert match is not None, f"no job {job} in {workflow}"
    return "".join(line for line in match.group(1).splitlines(keepends=True) if not line.lstrip().startswith("#"))


class SplitTest(unittest.TestCase):
    def test_when_a_job_can_publish_it_installs_builds_and_checks_nothing(self) -> None:
        for split in SPLITS:
            with self.subTest(workflow=split.workflow, job=split.publish):
                block = job_block(split.workflow, split.publish)
                self.assertIn(split.holds, block)
                for command in INSTALLS_BUILDS_OR_CHECKS:
                    self.assertNotIn(command, block)

    def test_when_a_job_builds_or_checks_it_has_no_right_to_publish(self) -> None:
        for split in SPLITS:
            for job in split.builders:
                with self.subTest(workflow=split.workflow, job=job):
                    block = job_block(split.workflow, job)
                    for right in RIGHTS_TO_PUBLISH:
                        self.assertNotRegex(block, right)

    def test_when_a_job_names_no_permissions_it_gets_no_write_access(self) -> None:
        for workflow in sorted({split.workflow for split in SPLITS}):
            with self.subTest(workflow=workflow):
                default = re.search(r"^permissions:\n((?:  .*\n)+)", (WORKFLOWS / workflow).read_text(), re.MULTILINE)
                assert default is not None, f"{workflow} leaves its default permissions to the repository"
                self.assertNotRegex(default.group(1), r": write\b")

    def test_when_a_job_can_publish_it_waits_for_the_jobs_that_build_and_check(self) -> None:
        for split in SPLITS:
            block = job_block(split.workflow, split.publish)
            needs = re.search(r"needs:\s*\[([^\]]*)\]", block)
            assert needs is not None, f"{split.workflow} {split.publish} lists no needs"
            for job in split.builders:
                with self.subTest(workflow=split.workflow, job=split.publish, needs=job):
                    self.assertIn(job, [name.strip() for name in needs.group(1).split(",")])

    def test_when_the_vsix_publish_clis_are_installed_no_install_script_or_build_runs(self) -> None:
        script = extract_step_run(VSCE_SETUP.read_text(), "Install vsce and ovsx (no install scripts)")
        self.assertIn("npm ci --ignore-scripts", script)
        self.assertNotIn("npm run", script)


@unittest.skipUnless(shutil.which("bash") and shutil.which("sha256sum"), "the steps use bash and sha256sum")
class OnMainGuardTest(unittest.TestCase):
    """The steps that let only commits on main be published, run as written."""

    GUARDS = [
        (workflow.name, script)
        for workflow in sorted(WORKFLOWS.glob("*.yml"))
        for _, script in iter_step_runs(workflow.read_text())
        if "merge-base --is-ancestor" in script
    ]

    def git(self, repo: Path, *args: str) -> None:
        identity = ["-c", "user.name=test", "-c", "user.email=test@example.invalid"]
        subprocess.run(["git", "-C", str(repo), *identity, *args], check=True, capture_output=True)

    def clone_with_a_tag_named_like_main(self, root: Path) -> Path:
        upstream, clone = root / "upstream", root / "clone"
        upstream.mkdir()
        self.git(upstream, "init", "--quiet", "--initial-branch=main")
        self.git(upstream, "commit", "--quiet", "--allow-empty", "-m", "on main")
        self.git(upstream, "tag", "v1.0.0")
        self.git(upstream, "switch", "--quiet", "--create", "side")
        self.git(upstream, "commit", "--quiet", "--allow-empty", "-m", "never merged")
        self.git(upstream, "tag", "v9.9.9")
        self.git(upstream, "tag", "origin/main")
        self.git(upstream, "switch", "--quiet", "main")
        subprocess.run(["git", "clone", "--quiet", str(upstream), str(clone)], check=True, capture_output=True)
        return clone

    def test_every_publishing_workflow_has_a_guard(self) -> None:
        self.assertLessEqual(
            {"desktop-release.yml", "kotlin.yml", "publish-registries.yml", "python.yml", "ruby.yml"},
            {workflow for workflow, _ in self.GUARDS},
        )

    def test_when_a_tag_is_named_like_main_only_commits_on_main_pass(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            clone = self.clone_with_a_tag_named_like_main(Path(scratch))
            for tag, passes in (("v1.0.0", True), ("v9.9.9", False)):
                self.git(clone, "checkout", "--quiet", f"refs/tags/{tag}")
                for number, (workflow, script) in enumerate(self.GUARDS):
                    with self.subTest(workflow=workflow, guard=number, tag=tag):
                        done = subprocess.run(
                            ["bash", "-euo", "pipefail", "-c", script],
                            cwd=clone,
                            env={**os.environ, "TAG": tag},
                            capture_output=True,
                            text=True,
                        )
                        self.assertEqual(done.returncode == 0, passes, done.stdout + done.stderr)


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
                (out / name).parent.mkdir(parents=True, exist_ok=True)
                (out / name).write_text(f"built {name}")
            digests = self.recorded(record, output, out)
            for workflow, job, step in verify:
                with self.subTest(job=job, case="unchanged"):
                    done = self.step(workflow, job, step, out, **{variable: digests})
                    self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            changed, first = out / files[-1], out / files[0]
            extra = first.parent / f"extra-{first.name}"
            for case, alter, undo in (
                ("changed", lambda: changed.write_text("other"), lambda: changed.write_text(f"built {files[-1]}")),
                ("added", lambda: extra.write_text("other"), extra.unlink),
                ("removed", first.unlink, lambda: first.write_text(f"built {files[0]}")),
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

    def test_napi_uploads_only_the_recorded_tarballs(self) -> None:
        self.assert_only_the_recorded_files_pass(
            ["chordsketch-node-1.0.0.tgz", "chordsketch-node-linux-x64-gnu-1.0.0.tgz"],
            ("napi.yml", "stage-release-tarballs", "Record the digests"),
            "digests",
            [("napi.yml", job, "Require the recorded tarballs") for job in ("check-release-tarballs", "upload-release-tarballs")],
            "DIGESTS",
        )

    def test_kotlin_uploads_only_the_checked_publication(self) -> None:
        self.assert_only_the_recorded_files_pass(
            [f"chordsketch-1.0.0{suffix}" for suffix in ("-javadoc.jar", "-sources.jar", ".jar", ".module", ".pom")],
            ("kotlin.yml", "package", "Record the digests"),
            "digests",
            [("kotlin.yml", "publish", "Require the checked publication")],
            "DIGESTS",
        )

    def test_snap_store_receives_only_the_built_snap(self) -> None:
        self.assert_only_the_recorded_files_pass(
            ["chordsketch_1.0.0_amd64.snap"],
            ("post-release.yml", "build-snap", "Record the digests"),
            "digests",
            [("post-release.yml", "update-snap", "Require the built snap")],
            "DIGESTS",
        )

    def test_aur_receives_only_the_generated_files(self) -> None:
        self.assert_only_the_recorded_files_pass(
            [f"{package}/{name}" for package in ("chordsketch", "chordsketch-bin") for name in (".SRCINFO", "PKGBUILD")],
            ("post-release.yml", "generate-aur", "Record the digests"),
            "digests",
            [("post-release.yml", "update-aur", "Require the generated files")],
            "DIGESTS",
        )

    def test_flathub_receives_only_the_generated_files(self) -> None:
        self.assert_only_the_recorded_files_pass(
            ["cargo-sources.json", "io.github.koedame.chordsketch.yml", "node-sources.json"],
            ("desktop-release.yml", "flathub-files", "Record the digests"),
            "digests",
            [("desktop-release.yml", "update-flathub", "Require the generated files")],
            "DIGESTS",
        )

    def test_dependabot_commits_only_the_generated_notice(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            generated, checkout = root / "notice", root / "checkout"
            for directory in (generated, checkout):
                directory.mkdir()
            notice = generated / "THIRD_PARTY_LICENSES.md"
            notice.write_text("generated")
            digest = self.recorded(("dependabot-licenses.yml", "regenerate", "Record the digest"), "digest", generated)
            verify = ("dependabot-licenses.yml", "push", "Require the generated notice", checkout)

            done = self.step(*verify, DIGEST=digest, RUNNER_TEMP=scratch)
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            self.assertEqual((checkout / notice.name).read_text(), "generated")

            notice.write_text("other")
            (checkout / notice.name).write_text("as committed")
            done = self.step(*verify, DIGEST=digest, RUNNER_TEMP=scratch)
            self.assertNotEqual(done.returncode, 0)
            self.assertEqual((checkout / notice.name).read_text(), "as committed")


if __name__ == "__main__":
    unittest.main()
