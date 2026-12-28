#!/usr/bin/env python3
"""Tests for `scripts/publish-registries.py`.

The script decides, inside `publish-registries.yml`, what reaches crates.io
and npm. These tests pin the decisions a registry would otherwise be the
first to notice:

  1. `plan` lists every package of the release, for the token check, and as
     pending exactly those the registries do not serve yet, for the builds
     and the upload; reads them from the release manifest; and refuses a
     package that has never been published, since trusted publishing cannot
     create one.
  2. Every package with a publish definition is published with the release,
     so none can be left without a way to reach its registry.
  3. The napi platform packages are published before their resolver.
  4. A failed OIDC token exchange names the package and what its trusted
     publisher must say.
  5. After publishing, the script waits for npm to serve every package and
     fails naming the ones it never serves.
  6. A check with nothing pending builds nothing: npm 11 refuses a dry run
     over a published version, which a check between releases hit.
  7. The napi tarballs are traced to napi.yml's build provenance before
     anything installs or runs them, and again before they are published.
  8. The job that holds the OIDC token runs none of the packages' code: the
     checks that build, install and run it are in a job with no `id-token`.
  9. What npm would upload from a staged tarball is the package it is staged
     as: one manifest, with its name, version and `publishConfig`.

Stdlib `unittest` only, and the `npm` the manifests are read with. Nothing
here touches the network.
"""

from __future__ import annotations

import contextlib
import gzip
import importlib.util
import io
import json
import os
import re
import shutil
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS_DIR))

_spec = importlib.util.spec_from_file_location("publish_registries", SCRIPTS_DIR / "publish-registries.py")
assert _spec is not None and _spec.loader is not None
publish = importlib.util.module_from_spec(_spec)
sys.modules["publish_registries"] = publish
_spec.loader.exec_module(publish)

REPO_ROOT = publish.REPO_ROOT
WORKFLOW = REPO_ROOT / ".github" / "workflows" / "publish-registries.yml"


def registry(serving: set[tuple[str, str | None]]):
    """A `served(kind, name, version)` that answers from a set of (name, version)."""

    def served(kind: str, name: str, version: str | None) -> bool:
        if version is None:
            return any(entry[0] == name for entry in serving)
        return (name, version) in serving

    return served


class PlanTest(unittest.TestCase):
    def setUp(self) -> None:
        self.crates, self.npm = publish.workspace_packages(REPO_ROOT)
        self.crate_versions = publish.crate_versions(REPO_ROOT)

    def everything_published(self) -> set[tuple[str, str | None]]:
        serving = {(c, self.crate_versions[c]) for c in self.crates}
        serving |= {(p, publish.npm_version(REPO_ROOT, p)) for p in publish.checks.NPM_PACKAGES}
        return serving

    def test_the_release_publishes_the_tag_versioned_crates_and_npm_packages_of_the_manifest(self) -> None:
        self.assertIn("chordsketch", self.crates)
        self.assertIn("@chordsketch/wasm", self.npm)
        self.assertIn("@chordsketch/node-darwin-arm64", self.npm)
        self.assertIn("@chordsketch/react", self.npm)

    def test_every_npm_package_with_a_publish_definition_is_published_with_the_release(self) -> None:
        self.assertEqual(sorted(self.npm), sorted(publish.checks.NPM_PACKAGES))

    def test_every_crate_with_a_publish_definition_is_published_with_the_release(self) -> None:
        self.assertEqual(sorted(self.crates), sorted(publish.checks.CRATES))

    def test_every_package_of_the_set_is_listed_even_when_all_are_published(self) -> None:
        result = publish.plan(REPO_ROOT, registry(self.everything_published()))
        self.assertEqual((result.crates, result.npm), (self.crates, self.npm))
        self.assertEqual((result.pending_crates, result.pending_npm, result.problems), ([], [], []))

    def test_only_the_unserved_versions_are_pending(self) -> None:
        serving = self.everything_published()
        serving.discard(("chordsketch", self.crate_versions["chordsketch"]))
        serving.add(("chordsketch", "0.0.1"))
        wasm = publish.npm_version(REPO_ROOT, "@chordsketch/wasm")
        serving.discard(("@chordsketch/wasm", wasm))
        serving.add(("@chordsketch/wasm", "0.0.1"))
        result = publish.plan(REPO_ROOT, registry(serving))
        self.assertEqual(result.pending_crates, ["chordsketch"])
        self.assertEqual(result.pending_npm, ["@chordsketch/wasm"])
        self.assertEqual(result.problems, [])

    def test_a_package_that_was_never_published_is_refused_by_name(self) -> None:
        serving = {entry for entry in self.everything_published() if entry[0] not in ("chordsketch-mcp", "@chordsketch/wasm-export")}
        result = publish.plan(REPO_ROOT, registry(serving))
        self.assertEqual(result.pending_crates, ["chordsketch-mcp"])
        self.assertEqual(result.pending_npm, ["@chordsketch/wasm-export"])
        self.assertEqual(len(result.problems), 2)
        self.assertIn("chordsketch-mcp has never been published", result.problems[0])
        self.assertIn("publish-new", result.problems[0])
        self.assertIn("@chordsketch/wasm-export has never been published", result.problems[1])



class WorkflowTest(unittest.TestCase):
    def workflow_input_options(self, name: str) -> list[str]:
        text = WORKFLOW.read_text()
        block = re.search(rf"^      {name}:\n(?:        .*\n)*?        options:\n((?:          - .*\n)+)", text, re.MULTILINE)
        assert block is not None, f"no options for input {name}"
        return [line.strip()[2:].strip('"') for line in block.group(1).splitlines()]

    def test_mode_choices_are_what_the_script_accepts(self) -> None:
        self.assertEqual(self.workflow_input_options("mode"), ["check", "publish"])

    def test_script_runs_as_invoked_by_path(self) -> None:
        script = SCRIPTS_DIR / "publish-registries.py"
        self.assertTrue(script.read_text().startswith("#!/usr/bin/env python3\n"))
        self.assertTrue(os.access(script, os.X_OK), f"{script} is not executable")


def tar_entry(path: str, manifest: dict) -> bytes:
    data = json.dumps(manifest).encode()
    info = tarfile.TarInfo(path)
    info.size = len(data)
    return info.tobuf() + data + b"\0" * (-len(data) % tarfile.BLOCKSIZE)


def tar_gz(*blocks: bytes) -> bytes:
    return gzip.compress(b"".join(blocks) + b"\0" * 2 * tarfile.BLOCKSIZE)


def repo_manifest(package: str, **changes: object) -> dict:
    repo = publish.npm_manifest_in_repo(REPO_ROOT, package)
    return {key: repo[key] for key in ("name", "version", "publishConfig") if key in repo} | changes


def stage(out: Path, package: str, tarball: bytes | None = None) -> None:
    """Leave `package`'s tarball in `out` the way `npm-check` does."""
    name = publish.checks.npm_tarball_name(package, publish.npm_version(REPO_ROOT, package))
    if tarball is None:
        tarball = tar_gz(tar_entry("package/package.json", repo_manifest(package)))
    (out / name).write_bytes(tarball)
    (out / publish.STAGED_LIST).write_text(f"{name}\n")


def job_block(job: str) -> str:
    """The text of one top-level job of publish-registries.yml."""
    match = re.search(rf"^  {re.escape(job)}:\n((?:    .*\n|\n)+)", WORKFLOW.read_text(), re.MULTILINE)
    assert match is not None, f"no job {job}"
    return match.group(1)


class CredentialSeparationTest(unittest.TestCase):
    def test_the_jobs_that_run_the_packages_code_have_no_id_token_and_no_environment(self) -> None:
        for job, command in (("crates-check", "crates"), ("npm-check", "npm-check")):
            with self.subTest(job=job):
                block = job_block(job)
                self.assertNotIn("id-token", block)
                self.assertNotIn("environment:", block)
                self.assertIn(f"publish-registries.py {command}", block)

    def test_the_job_that_holds_the_crates_id_token_compiles_nothing(self) -> None:
        block = job_block("crates-io")
        self.assertIn("id-token: write", block)
        commands = [line.strip() for line in block.splitlines() if not line.strip().startswith("#")]
        cargo = [line for line in commands if re.search(r"\bcargo \w", line)]
        self.assertTrue(cargo)
        for line in cargo:
            self.assertRegex(line, r"^cargo publish (--dry-run )?--no-verify --locked ")
        self.assertFalse([line for line in commands if "publish-registries.py" in line or "cache" in line])

    def test_the_crates_publish_job_waits_for_the_checks(self) -> None:
        self.assertIn("needs: [plan, crates-check]", job_block("crates-io"))

    def test_older_versions_are_not_marked_when_a_job_of_the_publish_failed(self) -> None:
        self.assertIn("needs: [plan, crates-check, crates-io, npm-check, npm]", job_block("yank-old-versions"))

    def test_the_job_that_holds_the_id_token_runs_only_the_exchange_and_the_publish(self) -> None:
        block = job_block("npm")
        self.assertIn("id-token: write", block)
        self.assertIn("publish-registries.py npm ", block)
        self.assertNotIn("npm-check --", block)
        self.assertNotIn("wasm-pack", block, "building is the checking job's work")

    def test_the_publish_job_waits_for_the_checks(self) -> None:
        self.assertIn("needs: [plan, npm-check]", job_block("npm"))


class NapiProvenanceTest(unittest.TestCase):
    def download_that_leaves(self, names: list[str], out: Path):
        def fake_run(cmd, *args, **kwargs):
            if cmd[:3] == ["gh", "release", "download"]:
                for name in names:
                    (out / name).write_text("tarball")
            return mock.Mock(returncode=0)

        return fake_run

    def tarballs(self, out: Path) -> list[str]:
        return [publish.checks.npm_tarball_name(p, publish.npm_version(REPO_ROOT, p)) for p in publish.checks.NPM_PACKAGES if publish.checks.is_napi(p)]

    def test_a_tarball_without_provenance_is_refused_before_anything_runs_it(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch)
            names = self.tarballs(out)
            packages = [p for p in publish.checks.NPM_PACKAGES if publish.checks.is_napi(p)]

            def fake_run(cmd, *args, **kwargs):
                if cmd[:3] == ["gh", "attestation", "verify"]:
                    return mock.Mock(returncode=1)
                return self.download_that_leaves(names, out)(cmd)

            with mock.patch.object(publish, "run", side_effect=fake_run), mock.patch.object(publish.checks, "napi_problems") as ran:
                problems = publish.napi_release_tarballs(packages, "v1.2.3", out, "publish")
        ran.assert_not_called()
        self.assertEqual(len(problems), len(names))
        self.assertIn("no build provenance from napi.yml", problems[0])

    def test_the_tarballs_are_verified_against_the_napi_workflow_of_this_repository(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch)
            names = self.tarballs(out)
            packages = [p for p in publish.checks.NPM_PACKAGES if publish.checks.is_napi(p)]
            calls = []

            def fake_run(cmd, *args, **kwargs):
                calls.append(cmd)
                return self.download_that_leaves(names, out)(cmd)

            with mock.patch.object(publish, "run", side_effect=fake_run), mock.patch.object(publish.checks, "napi_problems", return_value=[]):
                self.assertEqual(publish.napi_release_tarballs(packages, "v1.2.3", out, "publish"), [])
        verified = [c for c in calls if c[:3] == ["gh", "attestation", "verify"]]
        self.assertEqual(len(verified), len(names))
        for command in verified:
            self.assertEqual(command[command.index("--signer-workflow") + 1], "koedame/chordsketch/.github/workflows/napi.yml")
            self.assertEqual(command[command.index("--repo") + 1], "koedame/chordsketch")


class PublishFromStagedTest(unittest.TestCase):
    def publish_args(self, packages: list[str], out: Path) -> list[str]:
        return ["npm", "--packages", json.dumps(packages), "--mode", "publish", "--out", str(out)]

    def test_a_package_the_checking_job_did_not_leave_is_not_published(self) -> None:
        printed = io.StringIO()
        with (
            tempfile.TemporaryDirectory() as scratch,
            mock.patch.object(publish, "publish_npm_packages") as published,
            contextlib.redirect_stdout(printed),
        ):
            self.assertEqual(publish.main(self.publish_args(["@chordsketch/wasm"], Path(scratch))), 1)
        published.assert_not_called()
        self.assertIn("was not checked and staged by npm-check", printed.getvalue())

    @unittest.skipUnless(shutil.which("npm"), "npm is not on PATH")
    def test_a_staged_non_napi_package_is_published_without_running_any_check(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch)
            stage(out, "@chordsketch/wasm")
            with (
                mock.patch.object(publish, "publish_npm_packages", return_value=[]) as published,
                mock.patch.object(publish.checks, "npm_problems") as built,
                mock.patch.object(publish, "run") as ran,
            ):
                code = publish.main(self.publish_args(["@chordsketch/wasm"], out))
        self.assertEqual(code, 0)
        published.assert_called_once()
        built.assert_not_called()
        ran.assert_not_called()

    @unittest.skipUnless(shutil.which("npm"), "npm is not on PATH")
    def test_a_staged_napi_tarball_is_verified_again_before_it_is_published(self) -> None:
        package = next(p for p in publish.checks.NPM_PACKAGES if publish.checks.is_napi(p))
        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch)
            stage(out, package)
            printed = io.StringIO()
            with (
                mock.patch.object(publish, "run", return_value=mock.Mock(returncode=1)),
                mock.patch.object(publish, "publish_npm_packages") as published,
                contextlib.redirect_stdout(printed),
            ):
                code = publish.main(self.publish_args([package], out))
        self.assertEqual(code, 1)
        published.assert_not_called()
        self.assertIn("has no build provenance from napi.yml", printed.getvalue())


@unittest.skipUnless(shutil.which("npm"), "npm is not on PATH")
class StagedManifestTest(unittest.TestCase):
    PACKAGE = "@chordsketch/wasm"

    def run_npm(self, tarball: bytes, mode: str = "publish") -> tuple[int, str, mock.Mock]:
        printed = io.StringIO()
        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch)
            stage(out, self.PACKAGE, tarball)
            with (
                mock.patch.object(publish, "publish_npm_packages", return_value=[]) as published,
                mock.patch.object(publish, "github_id_token", return_value="id-token"),
                mock.patch.object(publish, "npm_exchange_problem", return_value=""),
                contextlib.redirect_stdout(printed),
            ):
                code = publish.main(["npm", "--packages", json.dumps([self.PACKAGE]), "--mode", mode, "--out", str(out)])
        return code, printed.getvalue(), published

    def assert_refused(self, tarball: bytes, reason: str) -> None:
        for mode in ("publish", "check"):
            with self.subTest(mode=mode):
                code, printed, published = self.run_npm(tarball, mode)
                self.assertEqual(code, 1)
                self.assertIn(reason, printed)
                published.assert_not_called()

    def manifest_entry(self, path: str = "package/package.json", **changes: object) -> bytes:
        return tar_entry(path, repo_manifest(self.PACKAGE, **changes))

    def test_a_tarball_naming_another_package_is_refused(self) -> None:
        self.assert_refused(tar_gz(self.manifest_entry(name="@chordsketch/other")), "name in its package.json")

    def test_a_tarball_of_another_version_is_refused(self) -> None:
        self.assert_refused(tar_gz(self.manifest_entry(version="999.0.0")), "version in its package.json")

    def test_a_tarball_whose_publish_config_is_not_the_repositorys_is_refused(self) -> None:
        changed = {"access": "public", "registry": "https://registry.invalid/"}
        self.assert_refused(tar_gz(self.manifest_entry(publishConfig=changed)), "publishConfig in its package.json")

    def test_a_tarball_with_more_than_one_manifest_is_refused(self) -> None:
        first = self.manifest_entry()
        other = self.manifest_entry(name="@chordsketch/other")
        end = b"\0" * tarfile.BLOCKSIZE
        for label, tarball in (
            ("the same path twice", tar_gz(first, other)),
            ("a dot segment", tar_gz(first, self.manifest_entry("package/./package.json"))),
            ("an empty segment", tar_gz(first, self.manifest_entry("package//package.json"))),
            ("a second top directory", tar_gz(first, self.manifest_entry("other/package.json"))),
            ("another case", tar_gz(first, self.manifest_entry("package/Package.json"))),
            ("after one null block", tar_gz(first, end, other)),
            ("after the end of the archive", tar_gz(first, end, end, other)),
            ("in a second gzip member", gzip.compress(first) + tar_gz(other)),
        ):
            with self.subTest(label):
                code, printed, published = self.run_npm(tarball)
                self.assertEqual(code, 1, printed)
                published.assert_not_called()

    def test_a_file_that_is_not_a_gzipped_tar_is_refused(self) -> None:
        self.assert_refused(b"not a tarball", "cannot be read as a gzipped tar")

    def test_a_manifest_below_the_package_root_is_published(self) -> None:
        nested = self.manifest_entry("package/node/package.json", name="nested")
        code, printed, published = self.run_npm(tar_gz(self.manifest_entry(), nested))
        self.assertEqual(code, 0, printed)
        published.assert_called_once()


class NpmPublishOrderTest(unittest.TestCase):
    def test_platform_packages_come_before_their_resolver(self) -> None:
        order = publish.npm_publish_order(
            ["@chordsketch/wasm", "@chordsketch/node", "tree-sitter-chordpro", "@chordsketch/node-darwin-arm64"]
        )
        self.assertEqual(
            order,
            ["@chordsketch/node-darwin-arm64", "@chordsketch/node", "@chordsketch/wasm", "tree-sitter-chordpro"],
        )


class NpmExchangeTest(unittest.TestCase):
    def test_a_token_in_the_answer_is_no_problem(self) -> None:
        self.assertEqual(publish.interpret_npm_exchange("@chordsketch/wasm", 201, json.dumps({"token": "npm_x"})), "")

    def test_a_refused_exchange_names_the_package_and_the_expected_publisher(self) -> None:
        problem = publish.interpret_npm_exchange(
            "@chordsketch/vue", 404, json.dumps({"message": "No trusted publisher configured"})
        )
        self.assertIn("@chordsketch/vue", problem)
        self.assertIn("No trusted publisher configured", problem)
        self.assertIn("publish-registries.yml", problem)
        self.assertIn("environment npm", problem)

    def test_an_answer_without_a_token_is_a_problem(self) -> None:
        self.assertIn("no publish token", publish.interpret_npm_exchange("tree-sitter-chordpro", 201, "{}"))

    def test_the_exchange_url_escapes_the_scope_as_npm_does(self) -> None:
        calls = []

        def fetch(url: str, **kwargs: object) -> tuple[int, str]:
            calls.append((url, kwargs))
            return 201, json.dumps({"token": "npm_x"})

        self.assertEqual(publish.npm_exchange_problem("@chordsketch/react-ui", "id-token", fetch), "")
        url, kwargs = calls[0]
        self.assertEqual(url, "https://registry.npmjs.org/-/npm/v1/oidc/token/exchange/package/@chordsketch%2freact-ui")
        self.assertEqual(kwargs["method"], "POST")
        self.assertEqual(kwargs["headers"]["Authorization"], "Bearer id-token")  # type: ignore[index]

    def test_a_job_without_id_token_permission_says_so(self) -> None:
        with mock.patch.dict(os.environ, {}, clear=True):
            with self.assertRaises(SystemExit), mock.patch("builtins.print") as printed:
                publish.github_id_token("npm:registry.npmjs.org")
        self.assertIn("id-token: write", printed.call_args.args[0])


class WaitUntilServedTest(unittest.TestCase):
    """0.6.0 published six napi packages, looked them up straight away, got
    four 404s while npm was still processing them, and reported success."""

    def test_packages_served_after_a_lag_pass(self) -> None:
        lookups: dict[str, int] = {}

        def served(name: str, version: str) -> bool:
            lookups[name] = lookups.get(name, 0) + 1
            return lookups[name] > 2

        self.assertEqual(publish.wait_until_served({"a": "1.0.0", "b": "1.0.0"}, served, attempts=5, interval=0), [])

    def test_a_package_never_served_fails_and_is_named(self) -> None:
        problems = publish.wait_until_served(
            {"@chordsketch/node": "1.0.0", "@chordsketch/node-darwin-arm64": "1.0.0"},
            lambda name, version: name == "@chordsketch/node",
            attempts=3,
            interval=0,
        )
        self.assertEqual(len(problems), 1)
        self.assertIn("@chordsketch/node-darwin-arm64@1.0.0", problems[0])


class NothingPendingTest(unittest.TestCase):
    def test_a_check_with_no_pending_crate_runs_no_cargo(self) -> None:
        with mock.patch.object(publish.subprocess, "run") as cargo, mock.patch.object(publish.checks, "crates_problems") as problems:
            self.assertEqual(publish.main(["crates", "--crates", "[]"]), 0)
        cargo.assert_not_called()
        problems.assert_not_called()

    def test_a_check_with_no_pending_npm_package_only_exchanges_tokens(self) -> None:
        exchanged = []
        with (
            mock.patch.object(publish.checks, "npm_problems") as built,
            mock.patch.object(publish, "github_id_token", return_value="id-token"),
            mock.patch.object(publish, "npm_exchange_problem", side_effect=lambda p, t: exchanged.append(p) or ""),
            mock.patch.object(publish, "run") as ran,
        ):
            code = publish.main([
                "npm", "--packages", "[]", "--all-packages", json.dumps(["@chordsketch/wasm", "@chordsketch/node"]),
                "--mode", "check", "--out", str(Path(os.environ.get("TMPDIR", "/tmp")) / "publish-registries-test"),
            ])
        self.assertEqual(code, 0)
        built.assert_not_called()
        ran.assert_not_called()
        self.assertEqual(exchanged, ["@chordsketch/wasm", "@chordsketch/node"])


class ParserTest(unittest.TestCase):
    def test_cargo_version_is_read_from_cargo_dash_dash_version(self) -> None:
        self.assertEqual(publish.parse_cargo_version("cargo 1.98.1 (797e8a9bc 2026-08-05)\n"), (1, 98))
        self.assertIsNone(publish.parse_cargo_version("error: no such command"))


if __name__ == "__main__":
    unittest.main()
