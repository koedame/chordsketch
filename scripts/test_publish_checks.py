#!/usr/bin/env python3
"""Tests for `scripts/_publish_checks.py`.

The module decides whether a package could be published, for every pull
request and for the release preflight alike. These tests pin the decisions
that would otherwise only be exercised by a registry refusing an upload:

  1. Every package the release manifest lists has a publish definition, and
     every definition is a real package of this repository.
  2. crates.io's upload limit and the metadata every crate must carry.
  3. What must never be in a package: forbidden files, leaked credentials
     and large files nobody declared.
  4. A publish tool's warnings are problems, except the two cargo prints on
     every dry run of an already-published version.
  5. npm entry points, README and dependencies a user could not resolve.
  6. What the VS Code Marketplace / Open VSX, PyPI, RubyGems, Maven
     Central and the container registries require of their artifacts,
     including the VSIX set the publish jobs upload and the JNA layout the
     published jars lacked up to 0.6.0.
  7. With npm on PATH, `npm publish --dry-run` really does warn about the
     `repository.url` form that npm rewrote on four packages in 0.6.0, and
     the check turns that warning into a failure.
  8. The napi check narrows to the packages a resumed publish still has
     to upload, since npm 11 refuses a dry run over a published version.

Stdlib `unittest` only. Only the last group runs a tool (npm, offline).
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import re
import shutil
import sys
import tarfile
import tempfile
import textwrap
import unittest
import zipfile
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS_DIR))

import _publish_checks as checks  # noqa: E402
from _release_channels import load_channels  # noqa: E402

MIB = checks.MIB
MIT_TEXT = (checks.REPO_ROOT / "LICENSE").read_bytes()


def packed(path: str, data: bytes = b"", size: int | None = None) -> checks.PackedFile:
    return checks.PackedFile(path, len(data) if size is None else size, data)


# A third-party notice as far as the checks look: it reproduces the OFL the fonts are under.
NOTICE_WITH_OFL = b"# Third-Party Licenses\n\nSIL OPEN FONT LICENSE Version 1.1 - 26 February 2007\n"


def write_tarball(path: Path, top: str, files: dict[str, bytes]) -> None:
    with tarfile.open(path, "w:gz") as archive:
        for name, data in files.items():
            info = tarfile.TarInfo(f"{top}/{name}")
            info.size = len(data)
            archive.addfile(info, io.BytesIO(data))


class DefinitionCoverageTest(unittest.TestCase):
    def test_when_the_manifest_lists_an_npm_package_it_has_a_publish_definition(self) -> None:
        npm = {c.package for c in load_channels() if c.kind == "npm"}
        self.assertTrue(npm)
        self.assertEqual(npm - set(checks.NPM_PACKAGES), set())

    def test_when_an_npm_package_has_a_publish_definition_the_manifest_lists_it(self) -> None:
        npm = {c.package for c in load_channels() if c.kind == "npm"}
        self.assertEqual(set(checks.NPM_PACKAGES) - npm, set())

    def test_when_an_npm_package_is_defined_its_directory_holds_that_package(self) -> None:
        for name, package in checks.NPM_PACKAGES.items():
            manifest = json.loads((checks.REPO_ROOT / package.directory / "package.json").read_text())
            self.assertEqual(manifest["name"], name)

    def test_when_the_manifest_lists_a_crate_it_has_a_publish_definition_and_vice_versa(self) -> None:
        crates = {c.package for c in load_channels() if c.kind == "crates-io"}
        self.assertEqual(crates, set(checks.CRATES))

    def test_when_a_large_file_is_declared_the_file_exists_in_the_source_tree(self) -> None:
        for crate in checks.CRATES.values():
            directory = checks.REPO_ROOT / "crates" / crate.name.removeprefix("chordsketch-")
            for glob in crate.large_files:
                self.assertTrue(list(directory.glob(glob)), f"{crate.name}: {glob}")

    def test_when_napi_packages_are_staged_the_staging_script_exists_and_is_executable(self) -> None:
        script = checks.REPO_ROOT / "crates/napi/scripts/stage-release-tarballs.sh"
        self.assertTrue(script.is_file())
        self.assertTrue(script.stat().st_mode & 0o111)


class CrateSizeTest(unittest.TestCase):
    def test_when_a_crate_is_exactly_at_the_limit_it_passes(self) -> None:
        self.assertEqual(checks.crate_size_problems({"chordsketch": checks.CRATES_IO_MAX_UPLOAD}), [])

    def test_when_a_crate_is_over_the_limit_it_is_named_with_its_size(self) -> None:
        # chordsketch-render-pdf 0.6.0 packaged to 15.6 MiB and crates.io answered 413.
        problems = checks.crate_size_problems({"chordsketch-chordpro": 316_000, "chordsketch-render-pdf": 16_382_393})
        self.assertEqual(len(problems), 1)
        self.assertIn("chordsketch-render-pdf packages to 15.6 MiB", problems[0])

    def test_when_packaging_left_no_crate_file_it_is_not_assumed_to_fit(self) -> None:
        problems = checks.crate_size_problems({"chordsketch-mcp": None})
        self.assertEqual(len(problems), 1)
        self.assertIn("chordsketch-mcp", problems[0])


class CrateMetadataTest(unittest.TestCase):
    COMPLETE = {
        "name": "chordsketch",
        "description": "d",
        "license": "MIT",
        "repository": "https://github.com/koedame/chordsketch",
        "readme": "README.md",
        "publish": None,
    }

    def test_when_every_field_is_present_the_crate_passes(self) -> None:
        self.assertEqual(checks.crate_metadata_problems([self.COMPLETE], ["chordsketch"]), [])

    def test_when_a_crate_has_no_readme_it_is_reported(self) -> None:
        problems = checks.crate_metadata_problems([{**self.COMPLETE, "readme": None}], ["chordsketch"])
        self.assertEqual(problems, ["chordsketch has no `readme` in its Cargo.toml"])

    def test_when_a_crate_uses_a_license_file_instead_of_a_license_it_passes(self) -> None:
        package = {**self.COMPLETE, "license": None, "license_file": "LICENSE"}
        self.assertEqual(checks.crate_metadata_problems([package], ["chordsketch"]), [])

    def test_when_a_crate_sets_publish_false_it_is_reported(self) -> None:
        problems = checks.crate_metadata_problems([{**self.COMPLETE, "publish": []}], ["chordsketch"])
        self.assertIn("publish = false", problems[0])

    def test_when_the_named_readme_is_not_packaged_it_is_reported(self) -> None:
        problems = checks.crate_readme_problems("chordsketch", "README.md", [packed("src/lib.rs")])
        self.assertEqual(len(problems), 1)


class ContentTest(unittest.TestCase):
    def test_when_a_package_carries_a_dotenv_file_in_a_subdirectory_it_is_reported(self) -> None:
        problems = checks.content_problems("pkg", [packed("tests/fixtures/.env", b"X=1")], ())
        self.assertEqual(len(problems), 1)
        self.assertIn("tests/fixtures/.env", problems[0])

    def test_when_a_file_contains_a_private_key_it_is_reported(self) -> None:
        key = b"-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n"
        problems = checks.content_problems("pkg", [packed("src/data.txt", key)], ())
        self.assertEqual(problems, ["pkg would publish what looks like a private key in `src/data.txt`"])

    def test_when_a_file_contains_an_npm_token_it_is_reported(self) -> None:
        problems = checks.content_problems("pkg", [packed("dist/index.js", b'token="npm_' + b"a" * 36 + b'"')], ())
        self.assertIn("npm token", problems[0])

    def test_when_an_undeclared_file_is_over_one_mib_it_is_reported(self) -> None:
        problems = checks.content_problems("pkg", [packed("tests/golden/out.pdf", size=5 * MIB)], ())
        self.assertEqual(len(problems), 1)
        self.assertIn("`tests/golden/out.pdf` (5.0 MiB)", problems[0])

    def test_when_a_large_file_is_declared_it_passes(self) -> None:
        files = [packed("assets/font.otf", size=6 * MIB)]
        self.assertEqual(checks.content_problems("pkg", files, ("assets/font.otf",)), [])

    def test_when_a_declared_large_file_is_no_longer_packed_the_declaration_is_reported_as_stale(self) -> None:
        problems = checks.content_problems("pkg", [packed("assets/other.otf", size=10)], ("assets/font.otf",))
        self.assertEqual(len(problems), 1)
        self.assertIn("stale", problems[0])

    def test_when_a_declared_file_shrinks_below_one_mib_it_still_passes(self) -> None:
        self.assertEqual(checks.content_problems("pkg", [packed("dist/index.js.map", size=MIB - 1)], ("dist/index.js.map",)), [])

    def test_when_a_file_only_mentions_a_forbidden_name_it_passes(self) -> None:
        files = [packed("src/env.rs", b"// reads .env files"), packed("src/key.rs", b"fn key() {}")]
        self.assertEqual(checks.content_problems("pkg", files, ()), [])


class LicenseTest(unittest.TestCase):
    MIT = (checks.REPO_ROOT / "LICENSE").read_bytes()

    def test_when_the_package_carries_the_repository_license_it_passes(self) -> None:
        self.assertEqual(checks.license_problems("pkg", [packed("LICENSE", self.MIT)]), [])

    def test_when_the_license_has_windows_line_endings_it_passes(self) -> None:
        self.assertEqual(checks.license_problems("pkg", [packed("LICENSE", self.MIT.replace(b"\n", b"\r\n"))]), [])

    def test_when_the_package_has_no_license_file_it_is_reported(self) -> None:
        problems = checks.license_problems("chordsketch-chordpro", [packed("README.md", b"# x")])
        self.assertEqual(len(problems), 1)
        self.assertIn("chordsketch-chordpro would publish without `LICENSE`", problems[0])

    def test_when_the_license_is_only_in_a_subdirectory_it_is_reported(self) -> None:
        self.assertEqual(len(checks.license_problems("pkg", [packed("docs/LICENSE", self.MIT)])), 1)

    def test_when_the_license_text_differs_from_the_repository_license_it_is_reported(self) -> None:
        problems = checks.license_problems("pkg", [packed("LICENSE", b"Some other terms\n")])
        self.assertEqual(len(problems), 1)
        self.assertIn("differs from the repository's LICENSE", problems[0])

    def test_when_an_sdist_keeps_the_license_under_its_top_directory_that_location_is_checked(self) -> None:
        location = "chordsketch-1.2.0/LICENSE"
        self.assertEqual(checks.license_problems("sdist", [packed(location, self.MIT)], location), [])
        self.assertEqual(len(checks.license_problems("sdist", [packed("LICENSE", self.MIT)], location)), 1)

    def test_when_a_published_crate_is_packaged_from_its_directory_it_holds_the_license(self) -> None:
        for crate in checks.CRATES.values():
            directory = "cli" if crate.name == "chordsketch" else crate.name.removeprefix("chordsketch-")
            self.assertEqual((checks.REPO_ROOT / "crates" / directory / "LICENSE").read_bytes(), self.MIT, crate.name)

    def test_when_an_npm_package_is_packed_from_its_directory_it_holds_the_license(self) -> None:
        for name, package in checks.NPM_PACKAGES.items():
            self.assertEqual((checks.REPO_ROOT / package.directory / "LICENSE").read_bytes(), self.MIT, name)

    def test_when_the_python_and_ruby_packages_are_built_from_their_directories_they_hold_the_license(self) -> None:
        for directory in (checks.PYTHON_DIST_DIR, checks.RUBY_GEM_DIR):
            self.assertEqual((checks.REPO_ROOT / directory / "LICENSE").read_bytes(), self.MIT, directory)

    def test_when_the_gemspec_lists_the_files_to_pack_it_lists_the_license(self) -> None:
        gemspec = (checks.REPO_ROOT / checks.RUBY_GEM_DIR / "chordsketch.gemspec").read_text()
        self.assertRegex(gemspec, r's\.files\s*=\s*\[[^\]]*"LICENSE"')


class LucideLicenseTest(unittest.TestCase):
    LICENSE = (checks.REPO_ROOT / checks.LUCIDE_SOURCE).read_bytes()
    CARET = b"a{background:url(\"data:image/svg+xml;utf8,<svg viewBox='0 0 24 24' stroke-linecap='round' stroke-linejoin='round'><path d='m7 15 5 5 5-5'/></svg>\")}"
    OWN_ICON = b"a{background:url('data:image/svg+xml,%3Csvg viewBox=%270 0 24 24%27%3E%3Cpath d=%27M3 9v6%27/%3E%3C/svg%3E')}"

    def test_when_a_stylesheet_carries_a_lucide_icon_and_the_license_is_shipped_it_passes(self) -> None:
        files = [packed("dist/styles.css", self.CARET), packed(checks.LUCIDE_LICENSE, self.LICENSE)]
        self.assertEqual(checks.lucide_license_problems("pkg", files), [])

    def test_when_a_stylesheet_carries_a_lucide_icon_without_the_license_it_is_reported(self) -> None:
        problems = checks.lucide_license_problems("@chordsketch/vue", [packed("dist/styles.css", self.CARET)])
        self.assertEqual(len(problems), 1)
        self.assertIn("without `LICENSE-LUCIDE.txt`", problems[0])

    def test_when_the_shipped_license_differs_from_the_original_it_is_reported(self) -> None:
        files = [packed("dist/styles.css", self.CARET), packed(checks.LUCIDE_LICENSE, b"ISC\n")]
        problems = checks.lucide_license_problems("pkg", files)
        self.assertEqual(len(problems), 1)
        self.assertIn("differs from", problems[0])

    def test_when_the_license_has_windows_line_endings_it_passes(self) -> None:
        files = [packed("dist/styles.css", self.CARET), packed(checks.LUCIDE_LICENSE, self.LICENSE.replace(b"\n", b"\r\n"))]
        self.assertEqual(checks.lucide_license_problems("pkg", files), [])

    def test_when_no_stylesheet_carries_a_lucide_icon_no_license_is_asked_for(self) -> None:
        files = [packed("dist/styles.css", self.OWN_ICON), packed("dist/index.js", self.CARET)]
        self.assertEqual(checks.lucide_license_problems("pkg", files), [])

    def test_when_a_published_package_stylesheet_carries_a_lucide_icon_it_lists_and_holds_the_license(self) -> None:
        for name, package in checks.NPM_PACKAGES.items():
            directory = checks.REPO_ROOT / package.directory
            sheets = [packed(str(path.relative_to(directory)), path.read_bytes()) for path in (directory / "src").rglob("*.css")] if (directory / "src").is_dir() else []
            if not checks.lucide_icon_files(sheets):
                continue
            self.assertEqual((directory / checks.LUCIDE_LICENSE).read_bytes(), self.LICENSE, name)
            self.assertIn(checks.LUCIDE_LICENSE, json.loads((directory / "package.json").read_text())["files"], name)


class HomebrewFieldTest(unittest.TestCase):
    def test_when_a_formula_sets_a_field_to_a_string_it_is_declared(self) -> None:
        self.assertTrue(checks.formula_declares('class X < Formula\n  license "MIT"\nend\n', "license"))

    def test_when_a_formula_sets_the_license_to_several_it_is_declared(self) -> None:
        self.assertTrue(checks.formula_declares('class X < Formula\n  license all_of: ["AGPL-3.0-only", "MIT"]\nend\n', "license"))

    def test_when_a_formula_has_no_license_line_it_is_not_declared(self) -> None:
        self.assertFalse(checks.formula_declares('class X < Formula\n  # license "MIT"\n  desc "x"\nend\n', "license"))

    def test_when_the_shipped_desktop_template_is_read_its_license_is_declared_as_the_application_layer_and_what_it_bundles(self) -> None:
        text = (checks.REPO_ROOT / "packaging/homebrew/chordsketch-desktop-formula.rb.template").read_text()
        self.assertTrue(checks.formula_declares(text, "license"))
        self.assertIn('license all_of: ["AGPL-3.0-only", "MIT", "OFL-1.1"]', text)


class ToolWarningTest(unittest.TestCase):
    def test_when_cargo_warns_about_a_yanked_lock_entry_it_is_a_problem(self) -> None:
        output = (
            "   Packaging chordsketch v0.6.0\n"
            "warning: package `fastrand v2.4.0` in Cargo.lock is yanked in registry `crates-io`\n"
        )
        problems = checks.tool_warnings("cargo", output, prefix=checks.CARGO_WARNING, expected=checks.EXPECTED_CARGO_WARNINGS)
        self.assertEqual(len(problems), 1)
        self.assertIn("is yanked", problems[0])

    def test_when_cargo_colours_its_output_a_yanked_lock_entry_is_still_a_problem(self) -> None:
        # CI sets CARGO_TERM_COLOR=always; the first run of this check let the
        # yanked warning through because the colour codes hid the prefix.
        output = "\x1b[1m\x1b[33mwarning\x1b[0m: package `fastrand v2.4.0` in Cargo.lock is yanked in registry `crates-io`\n"
        problems = checks.tool_warnings("cargo", output, prefix=checks.CARGO_WARNING, expected=checks.EXPECTED_CARGO_WARNINGS)
        self.assertEqual(problems, ["cargo warned: warning: package `fastrand v2.4.0` in Cargo.lock is yanked in registry `crates-io`"])

    def test_when_cargo_dry_runs_an_already_published_version_its_two_notices_are_not_problems(self) -> None:
        output = (
            "warning: crate chordsketch-chordpro@0.6.0 already exists on crates.io index\n"
            "warning: aborting upload due to dry run\n"
        )
        problems = checks.tool_warnings("cargo", output, prefix=checks.CARGO_WARNING, expected=checks.EXPECTED_CARGO_WARNINGS)
        self.assertEqual(problems, [])

    def test_when_npm_rewrites_the_package_json_while_publishing_it_is_a_problem(self) -> None:
        output = (
            'npm warn publish npm auto-corrected some errors in your package.json when publishing.  Please run "npm pkg fix" to address these errors.\n'
            "npm notice package: tree-sitter-chordpro@0.6.0\n"
        )
        self.assertEqual(len(checks.tool_warnings("npm", output, prefix=checks.NPM_WARNING)), 1)


class CrateOflTest(unittest.TestCase):
    def test_when_a_crate_declares_the_ofl_and_packages_its_text_it_passes(self) -> None:
        files = [packed("assets/OFL.txt", NOTICE_WITH_OFL)]
        self.assertEqual(checks.crate_ofl_problems("chordsketch-render-pdf", "MIT AND OFL-1.1", files), [])

    def test_when_a_crate_declares_the_ofl_but_packages_no_text_it_is_reported(self) -> None:
        problems = checks.crate_ofl_problems("chordsketch-render-pdf", "MIT AND OFL-1.1", [packed("src/lib.rs", b"//")])
        self.assertEqual(len(problems), 1)
        self.assertIn("holds no copy of the SIL Open Font License", problems[0])

    def test_when_a_crate_is_plain_mit_no_ofl_text_is_required(self) -> None:
        self.assertEqual(checks.crate_ofl_problems("chordsketch-chordpro", "MIT", [packed("src/lib.rs", b"//")]), [])


class FormulaDeclaresTest(unittest.TestCase):
    def test_a_quoted_field_is_declared(self) -> None:
        self.assertTrue(checks.formula_declares('  desc "ChordPro file format parser and renderer"\n', "desc"))

    def test_a_keyword_field_like_license_all_of_is_declared(self) -> None:
        self.assertTrue(checks.formula_declares('  license all_of: ["MIT", "OFL-1.1"]\n', "license"))

    def test_a_field_that_is_absent_is_not_declared(self) -> None:
        self.assertFalse(checks.formula_declares('  desc "ChordPro file format parser and renderer"\n', "license"))

    def test_a_field_name_that_only_appears_as_a_substring_is_not_declared(self) -> None:
        self.assertFalse(checks.formula_declares('  homepage "https://example.com/license"\n', "license"))


class NpmManifestTest(unittest.TestCase):
    MANIFEST = {
        "name": "@chordsketch/example",
        "description": "d",
        "license": "MIT",
        "repository": {"type": "git", "url": "git+https://github.com/koedame/chordsketch.git"},
        "main": "./dist/index.cjs",
        "exports": {".": {"import": {"types": "./dist/index.d.ts", "default": "./dist/index.js"}}, "./package.json": "./package.json"},
    }
    FILES = [packed(p) for p in ("package.json", "README.md", "dist/index.cjs", "dist/index.js", "dist/index.d.ts")]

    def test_when_every_entry_point_is_packed_the_package_passes(self) -> None:
        self.assertEqual(checks.npm_manifest_problems(self.MANIFEST, self.FILES), [])

    def test_when_an_exports_target_is_not_packed_it_is_reported(self) -> None:
        files = [f for f in self.FILES if f.path != "dist/index.d.ts"]
        problems = checks.npm_manifest_problems(self.MANIFEST, files)
        self.assertEqual(problems, ["@chordsketch/example points `./dist/index.d.ts` at a file the packed tarball does not contain"])

    def test_when_main_names_a_directory_with_an_index_it_passes(self) -> None:
        manifest = {**self.MANIFEST, "main": "bindings/node", "exports": None}
        files = [*self.FILES, packed("bindings/node/index.js")]
        self.assertEqual(checks.npm_manifest_problems(manifest, files), [])

    def test_when_the_package_has_no_readme_it_is_reported(self) -> None:
        files = [f for f in self.FILES if f.path != "README.md"]
        self.assertIn("@chordsketch/example would publish without a README", checks.npm_manifest_problems(self.MANIFEST, files))

    def test_when_the_package_ships_wasm_without_the_third_party_notice_it_is_reported(self) -> None:
        files = [*self.FILES, packed("web/chordsketch_wasm_bg.wasm")]
        problems = checks.npm_manifest_problems(self.MANIFEST, files)
        self.assertEqual(len(problems), 1)
        self.assertIn("THIRD_PARTY_LICENSES.md", problems[0])

    def test_when_the_third_party_notice_lacks_the_ofl_text_it_is_reported(self) -> None:
        files = [*self.FILES, packed("web/chordsketch_wasm_bg.wasm"), packed("THIRD_PARTY_LICENSES.md", b"# Third-Party Licenses\n")]
        problems = checks.npm_manifest_problems(self.MANIFEST, files)
        self.assertEqual(len(problems), 1)
        self.assertIn("without the SIL Open Font License text", problems[0])

    def test_when_the_package_ships_a_native_addon_with_the_third_party_notice_it_passes(self) -> None:
        files = [*self.FILES, packed("chordsketch-napi.linux-x64-gnu.node"), packed("THIRD_PARTY_LICENSES.md", NOTICE_WITH_OFL)]
        self.assertEqual(checks.npm_manifest_problems(self.MANIFEST, files), [])

    def test_when_the_package_has_no_repository_it_is_reported(self) -> None:
        manifest = {k: v for k, v in self.MANIFEST.items() if k != "repository"}
        self.assertIn("@chordsketch/example has no `repository` in its package.json", checks.npm_manifest_problems(manifest, self.FILES))


class NpmDependencyTest(unittest.TestCase):
    @staticmethod
    def never_published(name: str, spec: str) -> bool:
        return False

    def test_when_a_dependency_points_at_a_local_path_it_is_reported(self) -> None:
        manifest = {"name": "a", "dependencies": {"@chordsketch/react": "file:../react"}}
        problems = checks.npm_dependency_problems(manifest, {}, lambda n, s: True)
        self.assertEqual(len(problems), 1)
        self.assertIn("file:../react", problems[0])

    def test_when_a_dependency_is_pinned_to_a_package_released_together_it_passes_without_asking_the_registry(self) -> None:
        manifest = {"name": "@chordsketch/node", "optionalDependencies": {"@chordsketch/node-darwin-arm64": "0.7.0"}}
        released = {"@chordsketch/node-darwin-arm64": "0.7.0"}
        self.assertEqual(checks.npm_dependency_problems(manifest, released, self.never_published), [])

    def test_when_a_dependency_is_the_caret_range_of_a_package_released_together_it_passes_without_asking_the_registry(self) -> None:
        manifest = {
            "name": "@chordsketch/react",
            "dependencies": {"@chordsketch/wasm": "^0.7.0"},
            "peerDependencies": {"@chordsketch/wasm-export": "^0.7.0"},
        }
        released = {"@chordsketch/wasm": "0.7.0", "@chordsketch/wasm-export": "0.7.0"}
        self.assertEqual(checks.npm_dependency_problems(manifest, released, self.never_published), [])

    def test_when_a_caret_range_names_another_version_than_the_one_released_together_the_registry_is_asked(self) -> None:
        manifest = {"name": "@chordsketch/vue", "dependencies": {"@chordsketch/wasm": "^0.6.0"}}
        problems = checks.npm_dependency_problems(manifest, {"@chordsketch/wasm": "0.7.0"}, self.never_published)
        self.assertEqual(problems, ["@chordsketch/vue dependencies `@chordsketch/wasm@^0.6.0` matches no version published on npm"])

    def test_when_no_published_version_satisfies_a_range_it_is_reported(self) -> None:
        manifest = {"name": "@chordsketch/react", "peerDependencies": {"@chordsketch/wasm-export": "^9.0.0"}}
        problems = checks.npm_dependency_problems(manifest, {"@chordsketch/wasm-export": "0.6.0"}, self.never_published)
        self.assertEqual(problems, ["@chordsketch/react peerDependencies `@chordsketch/wasm-export@^9.0.0` matches no version published on npm"])

    def test_when_a_published_version_satisfies_a_range_it_passes(self) -> None:
        manifest = {"name": "@chordsketch/vue", "dependencies": {"vue": ">=3.3"}}
        self.assertEqual(checks.npm_dependency_problems(manifest, {}, lambda n, s: (n, s) == ("vue", ">=3.3")), [])

    def test_when_a_dependency_uses_github_shorthand_it_is_reported(self) -> None:
        manifest = {"name": "a", "dependencies": {"x": "someone/x"}}
        self.assertEqual(len(checks.npm_dependency_problems(manifest, {}, lambda n, s: True)), 1)


class NapiSubsetTest(unittest.TestCase):
    """A publish that resumes after some napi packages went out checks only the rest.

    npm 11's `publish --dry-run` refuses a version that is already
    published, so checking all six again would fail every resumed publish.
    """

    def run_check(self, packages: list[str] | None) -> tuple[list[str], list[list[str]]]:
        checked: list[str] = []
        smoked: list[list[str]] = []
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            for name in checks.NPM_PACKAGES:
                if checks.is_napi(name):
                    (directory / checks.npm_tarball_name(name, "1.2.0")).write_bytes(b"")
            with (
                mock.patch.object(checks, "npm_tarball_problems", side_effect=lambda package, *a, **k: checked.append(package.name) or []),
                mock.patch.object(checks, "npm_smoke_problems", side_effect=lambda package, tarballs, *a: smoked.append([t.name for t in tarballs]) or []),
                mock.patch.object(checks, "host_napi_triple", return_value="linux-x64-gnu"),
            ):
                self.assertEqual(checks.napi_problems(directory, "1.2.0", {}, packages=packages), [])
        return checked, smoked

    def test_when_no_subset_is_given_all_six_are_checked_and_the_host_pair_is_smoked(self) -> None:
        checked, smoked = self.run_check(None)
        self.assertEqual(len(checked), 6)
        self.assertEqual(smoked, [["chordsketch-node-linux-x64-gnu-1.2.0.tgz", "chordsketch-node-1.2.0.tgz"]])

    def test_when_a_subset_is_given_only_those_are_checked(self) -> None:
        checked, smoked = self.run_check(["@chordsketch/node-darwin-arm64"])
        self.assertEqual(checked, ["@chordsketch/node-darwin-arm64"])
        self.assertEqual(smoked, [])

    def test_when_only_the_resolver_is_left_it_is_smoked_against_the_published_platform_package(self) -> None:
        checked, smoked = self.run_check(["@chordsketch/node"])
        self.assertEqual(checked, ["@chordsketch/node"])
        self.assertEqual(smoked, [["chordsketch-node-1.2.0.tgz"]])


class NamingTest(unittest.TestCase):
    def test_when_npm_packs_a_scoped_package_the_tarball_drops_the_at_sign(self) -> None:
        self.assertEqual(checks.npm_tarball_name("@chordsketch/node-win32-x64-msvc", "0.6.0"), "chordsketch-node-win32-x64-msvc-0.6.0.tgz")
        self.assertEqual(checks.npm_tarball_name("tree-sitter-chordpro", "0.6.0"), "tree-sitter-chordpro-0.6.0.tgz")

    def test_when_a_package_only_shares_the_napi_prefix_it_is_not_a_napi_package(self) -> None:
        self.assertTrue(checks.is_napi("@chordsketch/node-win32-x64-msvc"))
        self.assertFalse(checks.is_napi("@chordsketch/nodejs-helpers"))

    def test_when_a_crate_is_read_from_its_tarball_paths_are_relative_to_the_crate_root(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "x-1.0.0.crate"
            write_tarball(path, "x-1.0.0", {"Cargo.toml": b"[package]", "src/lib.rs": b""})
            self.assertEqual(sorted(f.path for f in checks.read_tarball(path)), ["Cargo.toml", "src/lib.rs"])


def write_zip(path: Path, files: dict[str, bytes]) -> None:
    import zipfile

    with zipfile.ZipFile(path, "w") as archive:
        for name, data in files.items():
            archive.writestr(name, data)


def png(width: int, height: int) -> bytes:
    return checks.PNG_SIGNATURE + b"\x00\x00\x00\rIHDR" + width.to_bytes(4, "big") + height.to_bytes(4, "big") + b"\x08\x06\x00\x00\x00"


class VsixTest(unittest.TestCase):
    MANIFEST = {
        "name": "chordsketch",
        "publisher": "koedame",
        "version": "1.2.0",
        "license": "MIT",
        "repository": {"type": "git", "url": "https://github.com/koedame/chordsketch.git"},
        "engines": {"vscode": "^1.85.0"},
        "icon": "icon.png",
    }
    LINUX = checks.VSCODE_TARGETS[0]

    def vsix(self, scratch: Path, name: str, manifest: dict, extra: dict[str, bytes], target: str = "") -> Path:
        path = scratch / name
        vsixmanifest = f'<Identity Id="chordsketch" TargetPlatform="{target}" />'.encode() if target else b"<Identity />"
        engine = {glob: b"\0asm" for glob in checks.VSIX_LARGE_FILES}
        write_zip(
            path,
            {
                "extension.vsixmanifest": vsixmanifest,
                "extension/package.json": json.dumps(manifest).encode(),
                "extension/icon.png": png(256, 256),
                "extension/THIRD_PARTY_LICENSES.md": NOTICE_WITH_OFL,
                "extension/LICENSE.txt": MIT_TEXT,
                **engine,
                **extra,
            },
        )
        return path

    def test_when_the_manifest_is_complete_and_the_icon_is_a_large_png_the_universal_vsix_passes(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            self.assertEqual(checks.vsix_problems(self.vsix(Path(scratch), "chordsketch-1.2.0.vsix", self.MANIFEST, {}), None), [])

    def test_when_the_vsix_lacks_the_third_party_notice_it_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "chordsketch-1.2.0.vsix"
            engine = {glob: b"\0asm" for glob in checks.VSIX_LARGE_FILES}
            write_zip(
                path,
                {
                    "extension.vsixmanifest": b"<Identity />",
                    "extension/package.json": json.dumps(self.MANIFEST).encode(),
                    "extension/icon.png": png(256, 256),
                    "extension/LICENSE.txt": MIT_TEXT,
                    **engine,
                },
            )
            problems = checks.vsix_problems(path, None)
        self.assertEqual(len(problems), 1)
        self.assertIn("extension/THIRD_PARTY_LICENSES.md", problems[0])

    def test_when_the_vsix_lacks_the_license_text_it_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "chordsketch-1.2.0.vsix"
            engine = {glob: b"\0asm" for glob in checks.VSIX_LARGE_FILES}
            write_zip(
                path,
                {
                    "extension.vsixmanifest": b"<Identity />",
                    "extension/package.json": json.dumps(self.MANIFEST).encode(),
                    "extension/icon.png": png(256, 256),
                    "extension/THIRD_PARTY_LICENSES.md": NOTICE_WITH_OFL,
                    **engine,
                },
            )
            problems = checks.vsix_problems(path, None)
        self.assertEqual(len(problems), 1)
        self.assertIn("extension/LICENSE.txt", problems[0])

    def test_when_the_version_carries_a_prerelease_suffix_the_marketplace_would_refuse_it(self) -> None:
        problems = checks.vsix_manifest_problems("x", {**self.MANIFEST, "version": "1.2.0-beta.1"}, [packed("extension/icon.png", png(256, 256))])
        self.assertEqual(len(problems), 1)
        self.assertIn("major.minor.patch", problems[0])

    def test_when_the_icon_is_an_svg_it_is_reported(self) -> None:
        problems = checks.vsix_manifest_problems("x", {**self.MANIFEST, "icon": "icon.svg"}, [packed("extension/icon.svg", b"<svg/>")])
        self.assertIn("not a PNG", problems[0])

    def test_when_the_icon_is_smaller_than_128_pixels_it_is_reported(self) -> None:
        problems = checks.vsix_manifest_problems("x", self.MANIFEST, [packed("extension/icon.png", png(64, 64))])
        self.assertIn("64x64", problems[0])

    def test_when_the_manifest_has_no_license_open_vsx_would_refuse_it(self) -> None:
        manifest = {k: v for k, v in self.MANIFEST.items() if k != "license"}
        self.assertIn("x has no `license` in its package.json", checks.vsix_manifest_problems("x", manifest, [packed("extension/icon.png", png(256, 256))]))

    def test_when_a_platform_vsix_lacks_its_language_server_it_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            path = self.vsix(Path(scratch), "chordsketch-linux-x64-1.2.0.vsix", self.MANIFEST, {}, target="linux-x64")
            problems = checks.vsix_problems(path, self.LINUX)
        self.assertEqual(len(problems), 1)
        self.assertIn("extension/server/linux-x64/chordsketch-lsp", problems[0])

    def test_when_a_platform_vsix_also_bundles_another_targets_server_it_is_reported(self) -> None:
        servers = {"extension/server/linux-x64/chordsketch-lsp": b"elf", "extension/server/win32-x64/chordsketch-lsp.exe": b"pe"}
        with tempfile.TemporaryDirectory() as scratch:
            path = self.vsix(Path(scratch), "chordsketch-linux-x64-1.2.0.vsix", self.MANIFEST, servers, target="linux-x64")
            problems = checks.vsix_problems(path, self.LINUX)
        self.assertEqual(len(problems), 1)
        self.assertIn("win32-x64", problems[0])

    def test_when_a_platform_vsix_is_not_marked_for_its_target_it_is_reported(self) -> None:
        servers = {"extension/server/linux-x64/chordsketch-lsp": b"elf"}
        with tempfile.TemporaryDirectory() as scratch:
            path = self.vsix(Path(scratch), "chordsketch-linux-x64-1.2.0.vsix", self.MANIFEST, servers, target="darwin-x64")
            problems = checks.vsix_problems(path, self.LINUX)
        self.assertEqual(problems, ["chordsketch-linux-x64-1.2.0.vsix is not marked as the linux-x64 build in extension.vsixmanifest"])

    def test_when_a_target_vsix_is_missing_from_the_set_the_publish_jobs_would_ship_an_incomplete_release(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            directory = Path(scratch)
            (directory / "package.json").write_text(json.dumps(self.MANIFEST))
            self.vsix(directory, "chordsketch-1.2.0.vsix", self.MANIFEST, {})
            problems = checks.vsix_set_problems(directory)
        self.assertEqual(len(problems), 1)
        self.assertIn("missing VSIX(es)", problems[0])
        self.assertIn("chordsketch-alpine-arm64-1.2.0.vsix", problems[0])


class PythonDistributionTest(unittest.TestCase):
    METADATA = "Metadata-Version: 2.4\nName: chordsketch\nVersion: 1.2.0\nSummary: s\nLicense: MIT\nRequires-Python: >=3.8\nProject-URL: Homepage, https://github.com/koedame/chordsketch\n\n# chordsketch\n"

    def test_when_the_core_metadata_is_complete_it_passes(self) -> None:
        self.assertEqual(checks.python_metadata_problems("w", checks.core_metadata(self.METADATA), True), [])

    def test_when_the_version_is_not_pep_440_pypi_would_refuse_it(self) -> None:
        metadata = checks.core_metadata(self.METADATA.replace("Version: 1.2.0", "Version: 1.2.0-beta"))
        self.assertEqual(checks.python_metadata_problems("w", metadata, True), ["w version `1.2.0-beta` is not a PEP 440 version PyPI accepts"])

    def test_when_there_is_no_long_description_it_is_reported(self) -> None:
        self.assertIn("long description", checks.python_metadata_problems("w", checks.core_metadata(self.METADATA), False)[0])

    def test_when_a_wheel_carries_a_bare_linux_tag_pypi_would_refuse_it(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            dist = Path(scratch)
            wheel = dist / "chordsketch-1.2.0-py3-none-linux_x86_64.whl"
            write_zip(wheel, {"chordsketch-1.2.0.dist-info/METADATA": self.METADATA.encode(), "chordsketch/_native/libchordsketch_ffi.so": b"elf"})
            problems = checks.python_dist_problems(dist, runner=lambda cmd, cwd, env=None: checks.subprocess.CompletedProcess(cmd, 0, ""))
        self.assertIn("chordsketch-1.2.0-py3-none-linux_x86_64.whl has a bare linux platform tag, which PyPI refuses; build it manylinux-compliant", problems)
        self.assertIn(f"no sdist in {dist}", problems)

    NOTICE = checks.THIRD_PARTY_NOTICE
    QUIET = staticmethod(lambda cmd, cwd, env=None: checks.subprocess.CompletedProcess(cmd, 0, ""))

    def dist(self, dist: Path, *, wheel_notice: bool = True, sdist_notice: bool = True) -> None:
        wheel_files = {"chordsketch-1.2.0.dist-info/METADATA": self.METADATA.encode(), "chordsketch/_native/libchordsketch_ffi.so": b"elf"}
        if wheel_notice:
            wheel_files[f"chordsketch-1.2.0.dist-info/licenses/{self.NOTICE}"] = NOTICE_WITH_OFL
        wheel_files["chordsketch-1.2.0.dist-info/licenses/LICENSE"] = MIT_TEXT
        write_zip(dist / "chordsketch-1.2.0-cp38-abi3-manylinux_2_17_x86_64.whl", wheel_files)
        sdist_files = {"PKG-INFO": self.METADATA.encode(), "crates/render-pdf/assets/NotoSansCJK-subset.otf": b"otf"}
        if sdist_notice:
            sdist_files[self.NOTICE] = NOTICE_WITH_OFL
        sdist_files["LICENSE"] = MIT_TEXT
        write_tarball(dist / "chordsketch-1.2.0.tar.gz", "chordsketch-1.2.0", sdist_files)

    def test_when_the_wheel_and_the_sdist_carry_the_third_party_notice_it_passes(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            self.dist(Path(scratch))
            self.assertEqual(checks.python_dist_problems(Path(scratch), runner=self.QUIET), [])

    def test_when_the_wheel_lacks_the_third_party_notice_it_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            self.dist(Path(scratch), wheel_notice=False)
            problems = checks.python_dist_problems(Path(scratch), runner=self.QUIET)
        self.assertEqual(len(problems), 1)
        self.assertIn(f"chordsketch-1.2.0.dist-info/licenses/{self.NOTICE}", problems[0])

    def test_when_the_sdist_lacks_the_third_party_notice_it_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            self.dist(Path(scratch), sdist_notice=False)
            problems = checks.python_dist_problems(Path(scratch), runner=self.QUIET)
        self.assertEqual(len(problems), 1)
        self.assertIn(f"chordsketch-1.2.0/{self.NOTICE}", problems[0])


class PythonCheckToolsTest(unittest.TestCase):
    def test_when_the_distributions_are_checked_twine_is_installed_from_the_hashed_requirements(self) -> None:
        commands = []

        def runner(cmd, cwd, env=None):
            commands.append(cmd)
            return checks.subprocess.CompletedProcess(cmd, 0, "")

        with tempfile.TemporaryDirectory() as scratch:
            checks.python_dist_problems(Path(scratch), runner=runner)
        installs = [cmd for cmd in commands if "install" in cmd and "--no-index" not in cmd]
        self.assertEqual(len(installs), 1)
        self.assertEqual(installs[0][installs[0].index("install") + 1 :], [
            "--quiet", "--require-hashes", "--only-binary", ":all:", "-r", str(checks.REPO_ROOT / checks.PYTHON_CHECK_REQUIREMENTS),
        ])
        requirements = (checks.REPO_ROOT / checks.PYTHON_CHECK_REQUIREMENTS).read_text()
        self.assertRegex(requirements, r"(?m)^twine==\d+\.\d+\.\d+ \\\n    --hash=sha256:")


class PythonLicenseTest(unittest.TestCase):
    """The sdist and the wheel each have to carry the license where installers look for it."""

    METADATA = PythonDistributionTest.METADATA
    MIT = (checks.REPO_ROOT / "LICENSE").read_bytes()

    def problems(self, wheel_files: dict[str, bytes], sdist_files: dict[str, bytes]) -> list[str]:
        with tempfile.TemporaryDirectory() as scratch:
            dist = Path(scratch)
            write_zip(dist / "chordsketch-1.2.0-py3-none-manylinux2014_x86_64.whl", wheel_files)
            write_tarball(dist / "chordsketch-1.2.0.tar.gz", "chordsketch-1.2.0", sdist_files)
            problems = checks.python_dist_problems(dist, runner=lambda cmd, cwd, env=None: checks.subprocess.CompletedProcess(cmd, 0, ""))
        return [p for p in problems if "MIT terms" in p or "differs from the repository" in p]

    WHEEL = {"chordsketch-1.2.0.dist-info/METADATA": METADATA.encode(), "chordsketch/_native/libchordsketch_ffi.so": b"elf"}

    def test_when_both_artifacts_carry_the_license_where_installers_look_for_it_it_passes(self) -> None:
        wheel = {**self.WHEEL, "chordsketch-1.2.0.dist-info/licenses/LICENSE": self.MIT}
        sdist = {"PKG-INFO": self.METADATA.encode(), "LICENSE": self.MIT}
        self.assertEqual(self.problems(wheel, sdist), [])

    def test_when_the_wheel_has_no_license_it_is_reported(self) -> None:
        sdist = {"PKG-INFO": self.METADATA.encode(), "LICENSE": self.MIT}
        problems = self.problems(self.WHEEL, sdist)
        self.assertEqual(len(problems), 1)
        self.assertIn("chordsketch-1.2.0.dist-info/licenses/LICENSE", problems[0])

    def test_when_the_sdist_has_the_license_only_inside_the_crate_directory_it_is_reported(self) -> None:
        wheel = {**self.WHEEL, "chordsketch-1.2.0.dist-info/licenses/LICENSE": self.MIT}
        sdist = {"PKG-INFO": self.METADATA.encode(), "crates/ffi/LICENSE": self.MIT}
        problems = self.problems(wheel, sdist)
        self.assertEqual(len(problems), 1)
        self.assertIn("chordsketch-1.2.0/LICENSE", problems[0])


class GemTest(unittest.TestCase):
    SPEC = {
        "name": "chordsketch",
        "version": "1.2.0",
        "summary": "s",
        "authors": ["koedame"],
        "licenses": ["MIT"],
        "homepage": "https://github.com/koedame/chordsketch",
        "files": ["lib/chordsketch.rb", *checks.GEM_PLATFORM_LIBRARIES],
    }

    def test_when_every_attribute_and_platform_library_is_present_it_passes(self) -> None:
        self.assertEqual(checks.gem_spec_problems("g", self.SPEC), [])

    def test_when_a_platform_library_is_not_in_the_gem_that_platform_is_named(self) -> None:
        spec = {**self.SPEC, "files": [f for f in self.SPEC["files"] if "windows" not in f]}
        problems = checks.gem_spec_problems("g", spec)
        self.assertEqual(len(problems), 1)
        self.assertIn("lib/x86_64-windows/chordsketch_ffi.dll", problems[0])

    def test_when_the_gemspec_has_no_license_it_is_reported(self) -> None:
        self.assertEqual(checks.gem_spec_problems("g", {**self.SPEC, "licenses": []}), ["g has no `licenses` in its gemspec"])

    def build_gem(self, directory: Path, *, notice: bool, license: bool = True) -> None:
        files = {path: b"lib" for path in ["lib/chordsketch.rb", *checks.GEM_PLATFORM_LIBRARIES]}
        if license:
            files["LICENSE"] = MIT_TEXT
        if notice:
            files[checks.THIRD_PARTY_NOTICE] = NOTICE_WITH_OFL
        with tarfile.open(directory / "data.tar.gz", "w:gz") as data:
            for name, content in files.items():
                info = tarfile.TarInfo(name)
                info.size = len(content)
                data.addfile(info, io.BytesIO(content))
        with tarfile.open(directory / "chordsketch-1.2.0.gem", "w") as gem:
            gem.add(directory / "data.tar.gz", arcname="data.tar.gz")

    def gem_problems(self, *, notice: bool, license: bool = True) -> list[str]:
        spec = {**self.SPEC, "files": [*self.SPEC["files"], *([checks.THIRD_PARTY_NOTICE] if notice else [])]}

        def runner(cmd, cwd, env=None):
            if cmd[:2] == ["gem", "build"]:
                self.build_gem(cwd, notice=notice, license=license)
                return checks.subprocess.CompletedProcess(cmd, 0, "")
            return checks.subprocess.CompletedProcess(cmd, 0, json.dumps(spec))

        with tempfile.TemporaryDirectory() as scratch:
            return checks.gem_problems(Path(scratch), runner=runner)

    def test_when_the_gem_carries_the_third_party_notice_it_passes(self) -> None:
        self.assertEqual(self.gem_problems(notice=True), [])

    def test_when_the_gem_lacks_the_license_it_is_reported(self) -> None:
        problems = self.gem_problems(notice=True, license=False)
        self.assertEqual(len(problems), 1)
        self.assertIn("would publish without `LICENSE`", problems[0])

    def test_when_the_gem_lacks_the_third_party_notice_it_is_reported(self) -> None:
        problems = self.gem_problems(notice=False)
        self.assertEqual(len(problems), 1)
        self.assertIn(checks.THIRD_PARTY_NOTICE, problems[0])


class MavenTest(unittest.TestCase):
    POM = b"""<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <groupId>me.koeda</groupId><artifactId>chordsketch</artifactId><version>1.2.0</version>
  <name>ChordSketch</name><description>d</description><url>https://github.com/koedame/chordsketch</url>
  <licenses><license><name>MIT</name></license></licenses>
  <developers><developer><name>koedame</name></developer></developers>
  <scm><url>u</url><connection>c</connection><developerConnection>d</developerConnection></scm>
  <dependencies>
    <dependency><groupId>net.java.dev.jna</groupId><artifactId>jna</artifactId><version>5.17.0</version><scope>runtime</scope></dependency>
    <dependency><groupId>org.jetbrains.kotlin</groupId><artifactId>kotlin-test</artifactId><version>1.9.25</version><scope>test</scope></dependency>
  </dependencies>
</project>"""

    def test_when_the_pom_has_everything_maven_central_requires_it_passes(self) -> None:
        self.assertEqual(checks.pom_problems("p", self.POM), [])

    def test_when_the_pom_has_no_scm_connection_it_is_reported(self) -> None:
        pom = self.POM.replace(b"<connection>c</connection>", b"")
        self.assertEqual(checks.pom_problems("p", pom), ["p has no <scm/connection>"])

    def test_when_the_version_is_a_snapshot_maven_central_would_refuse_it(self) -> None:
        pom = self.POM.replace(b"<artifactId>chordsketch</artifactId><version>1.2.0</version>", b"<artifactId>chordsketch</artifactId><version>1.2.0-SNAPSHOT</version>")
        self.assertIn("p is a SNAPSHOT, which Maven Central refuses", checks.pom_problems("p", pom))

    def test_when_a_dependency_is_test_scoped_it_is_left_off_the_smoke_classpath(self) -> None:
        self.assertEqual(checks.pom_runtime_dependencies(self.POM), [("net.java.dev.jna", "jna", "5.17.0")])

    def test_when_the_jar_keeps_the_download_artifacts_prefix_jna_cannot_find_the_library(self) -> None:
        # Every published jar up to 0.6.0 carried jni-linux-x86-64/... instead of linux-x86-64/...
        with tempfile.TemporaryDirectory() as scratch:
            repository = Path(scratch)
            directory = repository / "me/koeda/chordsketch/1.2.0"
            directory.mkdir(parents=True)
            for name in ("chordsketch-1.2.0.pom", "chordsketch-1.2.0-sources.jar", "chordsketch-1.2.0-javadoc.jar", "chordsketch-1.2.0.jar"):
                (directory / f"{name}.asc").write_text("sig")
            (directory / "chordsketch-1.2.0.pom").write_bytes(self.POM)
            for name in ("chordsketch-1.2.0-sources.jar", "chordsketch-1.2.0-javadoc.jar"):
                write_zip(directory / name, {"README": b""})
            write_zip(directory / "chordsketch-1.2.0.jar", {f"jni-{path}": b"lib" for path in checks.JAR_NATIVE_LIBRARIES})
            problems = checks.maven_repository_problems(repository, "1.2.0", runner=lambda cmd, cwd, env=None: checks.subprocess.CompletedProcess(cmd, 0, ""))
        missing = [p for p in problems if "where JNA looks" in p]
        self.assertEqual(len(missing), len(checks.JAR_NATIVE_LIBRARIES))


    def jar_problems(self, *, notice: bool, license: bool = True) -> list[str]:
        pom = re.sub(rb"<dependencies>.*</dependencies>", b"", self.POM, flags=re.DOTALL)
        with tempfile.TemporaryDirectory() as scratch:
            repository = Path(scratch)
            directory = repository / "me/koeda/chordsketch/1.2.0"
            directory.mkdir(parents=True)
            for name in ("chordsketch-1.2.0.pom", "chordsketch-1.2.0-sources.jar", "chordsketch-1.2.0-javadoc.jar", "chordsketch-1.2.0.jar"):
                (directory / f"{name}.asc").write_text("sig")
            (directory / "chordsketch-1.2.0.pom").write_bytes(pom)
            for name in ("chordsketch-1.2.0-sources.jar", "chordsketch-1.2.0-javadoc.jar"):
                write_zip(directory / name, {"README": b""})
            files = {path: b"lib" for path in checks.JAR_NATIVE_LIBRARIES}
            if notice:
                files[f"META-INF/{checks.THIRD_PARTY_NOTICE}"] = NOTICE_WITH_OFL
            if license:
                files["META-INF/LICENSE"] = (checks.REPO_ROOT / "LICENSE").read_bytes()
            write_zip(directory / "chordsketch-1.2.0.jar", files)
            return checks.maven_repository_problems(repository, "1.2.0", runner=lambda cmd, cwd, env=None: checks.subprocess.CompletedProcess(cmd, 0, ""))

    def test_when_the_jar_carries_the_third_party_notice_it_passes(self) -> None:
        self.assertEqual(self.jar_problems(notice=True), [])

    def test_when_the_jar_lacks_the_third_party_notice_it_is_reported(self) -> None:
        problems = self.jar_problems(notice=False)
        self.assertEqual(len(problems), 1)
        self.assertIn(f"META-INF/{checks.THIRD_PARTY_NOTICE}", problems[0])

    def test_when_the_jar_lacks_the_license_text_it_is_reported(self) -> None:
        problems = self.jar_problems(notice=True, license=False)
        self.assertEqual(len(problems), 1)
        self.assertIn("META-INF/LICENSE", problems[0])


class ContainerImageTest(unittest.TestCase):
    def test_when_the_image_gets_the_version_the_minor_and_latest_the_docker_hub_copy_finds_them(self) -> None:
        tags = ["ghcr.io/koedame/chordsketch:1.2.0", "ghcr.io/koedame/chordsketch:1.2", "ghcr.io/koedame/chordsketch:latest"]
        self.assertEqual(checks.container_tag_problems("v1.2.0", tags), [])

    def test_when_the_minor_tag_is_not_produced_the_docker_hub_copy_would_fail(self) -> None:
        tags = ["ghcr.io/koedame/chordsketch:1.2.0", "ghcr.io/koedame/chordsketch:latest"]
        problems = checks.container_tag_problems("v1.2.0", tags)
        self.assertEqual(len(problems), 1)
        self.assertIn("ghcr.io/koedame/chordsketch:1.2", problems[0])


class ChannelCoverageTest(unittest.TestCase):
    WORKFLOW = (checks.REPO_ROOT / ".github/workflows/publishable.yml").read_text()

    def test_when_the_manifest_lists_a_channel_the_required_check_covers_it(self) -> None:
        # A plain substring test would let "check-publishable.py npm" match
        # inside the unrelated "check-publishable.py npm-matrix" invocation,
        # so a dropped `npm` job would go unnoticed. Require the match not
        # be immediately followed by a word character or hyphen.
        uncovered = []
        for channel in load_channels():
            check = checks.channel_check(channel.id, channel.kind, channel.package)
            if check is None or not re.search(re.escape(check) + r"(?![\w-])", self.WORKFLOW):
                uncovered.append(f"{channel.id} ({check})")
        self.assertEqual(uncovered, [])

    def test_when_a_workflow_only_has_a_look_alike_invocation_the_channel_is_still_uncovered(self) -> None:
        # `npm-matrix` is a real, unrelated subcommand that starts with the
        # `npm` channel's check string; a workflow that dropped the real
        # `npm` job but kept `npm-matrix` must not read as covered.
        look_alike = 'run: echo "packages=$(python3 scripts/check-publishable.py npm-matrix)"'
        self.assertIsNone(re.search(re.escape("check-publishable.py npm") + r"(?![\w-])", look_alike))

    def test_when_a_job_exists_in_publishable_the_aggregate_job_needs_it(self) -> None:
        jobs = re.findall(r"^  ([a-z0-9-]+):\n", self.WORKFLOW[self.WORKFLOW.index("\njobs:\n") :], flags=re.MULTILINE)
        needs = self.WORKFLOW[self.WORKFLOW.index("\n  publishable:\n") :]
        missing = [job for job in jobs if job != "publishable" and f"- {job}\n" not in needs]
        self.assertEqual(missing, [])


class RequiredCheckGateTest(unittest.TestCase):
    """What the required `Publishable` job accepts as skipped, per event."""

    WORKFLOW = ChannelCoverageTest.WORKFLOW
    JOBS = re.findall(r"^      - ([a-z0-9-]+)$", WORKFLOW[WORKFLOW.index("\n  publishable:\n") :], flags=re.MULTILINE)

    def gate(self, event: str, *skipped: str) -> int:
        job = self.WORKFLOW[self.WORKFLOW.index("\n  publishable:\n") :]
        script = textwrap.dedent(job.split("python3 - <<'EOF'\n", 1)[1].split("\n          EOF", 1)[0])
        needs = {name: {"result": "skipped" if name in skipped else "success"} for name in self.JOBS}
        env = {**os.environ, "NEEDS": json.dumps(needs), "RUN": "true", "EVENT": event}
        return checks.subprocess.run(
            [sys.executable, "-c", script], env=env, stdout=checks.subprocess.DEVNULL
        ).returncode

    def test_when_the_merge_queue_leaves_out_flathub_and_macports_the_gate_passes(self) -> None:
        self.assertEqual(self.gate("merge_group", "flathub", "macports"), 0)

    def test_when_the_merge_queue_skips_any_other_job_the_gate_fails(self) -> None:
        for job in self.JOBS:
            if job in ("flathub", "macports"):
                continue
            with self.subTest(job=job):
                self.assertEqual(self.gate("merge_group", job), 1)

    def test_when_a_pull_request_or_nightly_run_skips_flathub_or_macports_the_gate_fails(self) -> None:
        for event in ("pull_request", "schedule", "workflow_dispatch"):
            for job in ("flathub", "macports"):
                with self.subTest(event=event, job=job):
                    self.assertEqual(self.gate(event, job), 1)

    def test_when_main_is_pushed_the_jobs_that_save_no_cache_may_be_skipped(self) -> None:
        self.assertEqual(self.gate("push", "flathub", "npm-packages", "macports", "nixpkgs-build"), 0)

    def test_the_merge_queue_condition_is_on_flathub_and_macports_only(self) -> None:
        blocks = re.split(r"^  (?=[a-z0-9-]+:\n)", self.WORKFLOW[self.WORKFLOW.index("\njobs:\n") :], flags=re.MULTILINE)
        left_out = {block.split(":", 1)[0] for block in blocks if "github.event_name != 'merge_group'" in block}
        self.assertEqual(left_out, {"flathub", "macports"})


class ReleaseAssetTest(unittest.TestCase):
    def test_when_release_yml_builds_its_matrix_every_cli_archive_is_an_asset(self) -> None:
        targets = checks.release_targets()
        self.assertIn("x86_64-pc-windows-msvc", targets)
        assets = checks.release_assets("1.2.0")
        self.assertIn(f"{checks.RELEASE_REPOSITORY_URL}v1.2.0/chordsketch-v1.2.0-x86_64-pc-windows-msvc.zip", assets)
        self.assertIn(f"{checks.RELEASE_REPOSITORY_URL}v1.2.0/chordsketch-v1.2.0-aarch64-unknown-linux-musl.tar.gz", assets)

    def test_when_a_manifest_downloads_an_archive_the_release_does_not_build_it_is_reported(self) -> None:
        text = "url https://github.com/koedame/chordsketch/releases/download/v1.2.0/chordsketch-v1.2.0-riscv64gc-unknown-linux-gnu.tar.gz"
        self.assertEqual(len(checks.download_url_problems("m", text, "1.2.0")), 1)

    def test_when_a_manifest_uses_ruby_interpolation_the_version_is_expanded_before_matching(self) -> None:
        text = 'url "https://github.com/koedame/chordsketch/releases/download/desktop-v#{version}/ChordSketch_#{version}_x64.dmg"'
        self.assertEqual(checks.download_url_problems("cask", text, "1.2.0"), [])

    def test_when_a_manifest_pairs_each_download_with_its_own_checksum_it_passes(self) -> None:
        arm = "chordsketch-v1.2.0-aarch64-apple-darwin.tar.gz"
        text = f'url "{checks.RELEASE_REPOSITORY_URL}v1.2.0/{arm}"\nsha256 "{checks.fake_sha256(arm)}"\n'
        self.assertEqual(checks.checksum_problems("formula", text, "1.2.0"), [])

    def test_when_a_manifest_swaps_two_targets_checksums_it_is_reported(self) -> None:
        arm = "chordsketch-v1.2.0-aarch64-apple-darwin.tar.gz"
        intel = "chordsketch-v1.2.0-x86_64-apple-darwin.tar.gz"
        text = (
            f'url "{checks.RELEASE_REPOSITORY_URL}v1.2.0/{arm}"\nsha256 "{checks.fake_sha256(intel)}"\n\n\n\n\n'
            f'url "{checks.RELEASE_REPOSITORY_URL}v1.2.0/{intel}"\nsha256 "{checks.fake_sha256(arm)}"\n'
        )
        self.assertEqual(len(checks.checksum_problems("formula", text, "1.2.0")), 2)

    def test_when_a_placeholder_is_left_unfilled_it_is_reported(self) -> None:
        self.assertIn("unfilled", checks.checksum_problems("m", "sha256 '{{SHA256_X}}'", "1.2.0")[0])


class CliArchiveTest(unittest.TestCase):
    def package_with(self, entries: dict[str, bytes]):
        """A runner standing in for pwsh: writes the zip `Package (Windows)` would."""

        def runner(cmd, cwd, env=None):
            if cmd[0] == "pwsh":
                write_zip(Path(cwd) / f"chordsketch-{env['VERSION']}-{env['TARGET']}.zip", entries)
            return checks.subprocess.CompletedProcess(cmd, 0, "")

        return runner

    def check(self, entries: dict[str, bytes]) -> list[str]:
        with tempfile.TemporaryDirectory() as scratch:
            binaries = Path(scratch)
            for name in ("chordsketch.exe", "chordsketch-lsp.exe"):
                (binaries / name).write_bytes(b"MZ")
            return checks.cli_archive_problems("1.2.0", "x86_64-pc-windows-msvc", binaries, self.package_with(entries))

    def test_when_the_windows_zip_has_the_executables_at_its_root_it_passes(self) -> None:
        entries = {"chordsketch.exe": b"MZ", "chordsketch-lsp.exe": b"MZ", "LICENSE": b"MIT", "NOTICE": b"n", "THIRD_PARTY_LICENSES.md": NOTICE_WITH_OFL, "README.md": b"#"}
        self.assertEqual(self.check(entries), [])

    def test_when_the_windows_zip_ships_a_notice_without_the_ofl_text_it_is_reported(self) -> None:
        entries = {"chordsketch.exe": b"MZ", "chordsketch-lsp.exe": b"MZ", "LICENSE": b"MIT", "NOTICE": b"n", "THIRD_PARTY_LICENSES.md": b"#", "README.md": b"#"}
        problems = self.check(entries)
        self.assertEqual(len(problems), 1)
        self.assertIn("THIRD_PARTY_LICENSES.md` without the SIL Open Font License text", problems[0])

    def test_when_the_windows_zip_wraps_the_executables_in_a_directory_scoop_cannot_find_them(self) -> None:
        top = "chordsketch-v1.2.0-x86_64-pc-windows-msvc"
        entries = {f"{top}/chordsketch.exe": b"MZ", f"{top}/chordsketch-lsp.exe": b"MZ", f"{top}/LICENSE": b"MIT", f"{top}/NOTICE": b"n", f"{top}/THIRD_PARTY_LICENSES.md": NOTICE_WITH_OFL, f"{top}/README.md": b"#"}
        problems = self.check(entries)
        self.assertEqual(problems, ["chordsketch-v1.2.0-x86_64-pc-windows-msvc.zip lacks LICENSE, NOTICE, README.md, THIRD_PARTY_LICENSES.md, chordsketch-lsp.exe, chordsketch.exe"])


class ChocolateyTemplateTest(unittest.TestCase):
    """The committed nuspec template, checked without the pwsh-only pack step below."""

    TEMPLATE = (checks.REPO_ROOT / "packaging/chocolatey/chordsketch.nuspec.template").read_text()

    def test_the_copyright_matches_the_repositorys_license(self) -> None:
        # The LICENSE line is the source of truth; a year bump there without
        # a matching template edit is exactly the drift this test catches.
        license_line = re.search(rb"^Copyright.*$", MIT_TEXT, re.MULTILINE).group(0).decode()
        self.assertIn(f"<copyright>{license_line}</copyright>", self.TEMPLATE)

    def test_the_icon_url_is_pinned_to_the_release_tag_on_jsdelivr(self) -> None:
        self.assertIn(
            "<iconUrl>https://cdn.jsdelivr.net/gh/koedame/chordsketch@v{{VERSION}}/assets/logo-128.png</iconUrl>",
            self.TEMPLATE,
        )
        self.assertNotIn("raw.githubusercontent.com", self.TEMPLATE)


class ChocolateyTest(unittest.TestCase):
    """`chocolatey_problems`, with a fake pwsh that writes the nupkg the real Pack step would."""

    VERSION = "1.2.0"
    ASSET = f"chordsketch-v{VERSION}-x86_64-pc-windows-msvc.zip"

    def nuspec(self, *, icon_url: str | None = None, copyright: str | None = "Copyright (c) 2025 koedame") -> bytes:
        icon_url = icon_url if icon_url is not None else f"https://cdn.jsdelivr.net/gh/koedame/chordsketch@v{self.VERSION}/assets/logo-128.png"
        copyright_element = f"<copyright>{copyright}</copyright>" if copyright else ""
        return f"""<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://schemas.microsoft.com/packaging/2015/06/nuspec.xsd">
  <metadata>
    <id>chordsketch</id>
    <version>{self.VERSION}</version>
    <title>ChordSketch</title>
    <authors>koedame</authors>
    <owners>koedame</owners>
    {copyright_element}
    <projectUrl>https://github.com/koedame/chordsketch</projectUrl>
    <iconUrl>{icon_url}</iconUrl>
    <licenseUrl>https://github.com/koedame/chordsketch/blob/main/LICENSE</licenseUrl>
    <packageSourceUrl>https://github.com/koedame/chordsketch/tree/main/packaging/chocolatey</packageSourceUrl>
    <description>d</description>
    <summary>s</summary>
    <tags>chordpro</tags>
  </metadata>
</package>""".encode()

    def install_ps1(self) -> bytes:
        return (
            "$packageArgs = @{\n"
            f"  url64bit = '{checks.RELEASE_REPOSITORY_URL}v{self.VERSION}/{self.ASSET}'\n"
            f"  checksum64 = '{checks.fake_sha256(self.ASSET)}'\n"
            "}\n"
        ).encode()

    def pack_with(self, nuspec: bytes):
        def runner(cmd, cwd, env=None):
            if cmd[0] == "pwsh":
                write_zip(
                    Path(cwd) / "choco-pkg" / f"chordsketch.{self.VERSION}.nupkg",
                    {"chordsketch.nuspec": nuspec, "tools/chocolateyInstall.ps1": self.install_ps1()},
                )
            return checks.subprocess.CompletedProcess(cmd, 0, "")

        return runner

    def check(self, nuspec: bytes) -> list[str]:
        with tempfile.TemporaryDirectory() as scratch:
            workspace = Path(scratch)
            (workspace / "choco-pkg").mkdir()
            return checks.chocolatey_problems(workspace, self.VERSION, self.pack_with(nuspec))

    def test_when_the_icon_is_pinned_to_the_release_tag_on_jsdelivr_it_passes(self) -> None:
        self.assertEqual(self.check(self.nuspec()), [])

    def test_when_the_icon_is_on_raw_githubusercontent_it_is_reported(self) -> None:
        bad = "https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo-128.png"
        problems = self.check(self.nuspec(icon_url=bad))
        self.assertTrue(any("iconUrl" in p for p in problems), problems)

    def test_when_the_icon_is_an_unpinned_jsdelivr_ref_it_is_reported(self) -> None:
        # An unpinned ref resolves against the live default branch, the same
        # mutability the moderators objected to on raw.githubusercontent.com.
        unpinned = "https://cdn.jsdelivr.net/gh/koedame/chordsketch/assets/logo-128.png"
        problems = self.check(self.nuspec(icon_url=unpinned))
        self.assertTrue(any("iconUrl" in p for p in problems), problems)

    def test_when_the_icon_is_pinned_to_a_different_version_than_the_package_it_is_reported(self) -> None:
        mismatched = "https://cdn.jsdelivr.net/gh/koedame/chordsketch@v9.9.9/assets/logo-128.png"
        problems = self.check(self.nuspec(icon_url=mismatched))
        self.assertTrue(any("iconUrl" in p for p in problems), problems)

    def test_when_the_nuspec_has_no_copyright_it_is_reported(self) -> None:
        problems = self.check(self.nuspec(copyright=None))
        self.assertTrue(any("copyright" in p for p in problems), problems)


class ShippedManifestTest(unittest.TestCase):
    """The hand-maintained manifests in `packaging/`, as they are committed."""

    VERSION = checks.cargo_package_version(checks.REPO_ROOT / "crates/cli/Cargo.toml")

    def test_when_the_winget_manifests_are_submitted_they_point_at_this_versions_release(self) -> None:
        self.assertEqual(checks.winget_problems(self.VERSION), [])

    def test_when_the_nixpkgs_template_is_submitted_its_metadata_is_complete(self) -> None:
        self.assertEqual(checks.nixpkgs_problems(self.VERSION), [])

    @unittest.skipUnless(shutil.which("bash"), "bash is not on PATH")
    def test_when_the_release_generates_the_scoop_manifest_it_is_complete(self) -> None:
        quiet = lambda cmd, cwd, env=None: checks.subprocess.run(  # noqa: E731
            cmd, cwd=cwd, env={**checks.os.environ, **(env or {})}, text=True, stdout=checks.subprocess.PIPE, stderr=checks.subprocess.STDOUT
        )
        self.assertEqual(checks.scoop_problems(self.VERSION, quiet), [])


def overlay_repo_root(scratch: Path, override_subpath: str) -> Path:
    """A `REPO_ROOT` look-alike: every top-level entry symlinked from the
    real repository except the one holding `override_subpath`, so a test
    can feed `winget_problems` / `nixpkgs_problems` a broken manifest
    without losing the real `.github/workflows/release.yml` those
    functions also read (for `release_assets`)."""
    top = override_subpath.split("/", 1)[0]
    for entry in checks.REPO_ROOT.iterdir():
        if entry.name != top:
            (scratch / entry.name).symlink_to(entry)
    real_top = checks.REPO_ROOT / top
    fake_top = scratch / top
    if real_top.is_dir():
        fake_top.mkdir()
        rest = override_subpath[len(top) + 1 :]
        second = rest.split("/", 1)[0]
        for entry in real_top.iterdir():
            if entry.name != second:
                (fake_top / entry.name).symlink_to(entry)
    return scratch


class WingetAndNixpkgsAdversarialTest(unittest.TestCase):
    """`winget_problems` / `nixpkgs_problems` are only exercised by
    `ShippedManifestTest` against the real, currently-correct manifests
    above; these feed each a broken one to prove the field checks fire."""

    WINGET_FILES = {
        "koedame.chordsketch.yaml": "PackageIdentifier: koedame.chordsketch\nPackageVersion: 1.2.0\nDefaultLocale: en-US\nManifestType: version\nManifestVersion: 1.6.0\n",
        "koedame.chordsketch.locale.en-US.yaml": "PackageIdentifier: koedame.chordsketch\nPackageVersion: 1.2.0\nPackageLocale: en-US\nPublisher: koedame\nPackageName: ChordSketch\nLicense: MIT\nShortDescription: s\nManifestType: defaultLocale\nManifestVersion: 1.6.0\n",
        "koedame.chordsketch.installer.yaml": "PackageIdentifier: koedame.chordsketch\nPackageVersion: 1.2.0\nInstallerType: zip\nManifestType: installer\nManifestVersion: 1.6.0\n",
    }

    def write_winget(self, scratch: Path, files: dict[str, str]) -> None:
        directory = scratch / "packaging/winget"
        directory.mkdir(parents=True)
        for name, text in files.items():
            (directory / name).write_text(text)

    def test_when_a_winget_manifest_is_at_a_different_version_it_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = overlay_repo_root(Path(scratch), "packaging/winget")
            self.write_winget(root, self.WINGET_FILES)
            with mock.patch.object(checks, "REPO_ROOT", root):
                problems = checks.winget_problems("1.3.0")
        self.assertTrue(any("PackageVersion" in p for p in problems), problems)

    def test_when_a_winget_locale_manifest_has_no_publisher_it_is_reported(self) -> None:
        files = dict(self.WINGET_FILES)
        files["koedame.chordsketch.locale.en-US.yaml"] = "\n".join(line for line in files["koedame.chordsketch.locale.en-US.yaml"].splitlines() if not line.startswith("Publisher:")) + "\n"
        with tempfile.TemporaryDirectory() as scratch:
            root = overlay_repo_root(Path(scratch), "packaging/winget")
            self.write_winget(root, files)
            with mock.patch.object(checks, "REPO_ROOT", root):
                problems = checks.winget_problems("1.2.0")
        self.assertTrue(any("Publisher" in p for p in problems), problems)

    def write_nix(self, scratch: Path, text: str) -> None:
        (scratch / "packaging/nix").mkdir(parents=True)
        (scratch / checks.NIX_PACKAGE).write_text(text)

    def test_when_the_nixpkgs_template_version_does_not_match_it_is_reported(self) -> None:
        text = 'version = "1.2.0";\nmeta = {\n  description = "d";\n  homepage = "h";\n  license = "l";\n  mainProgram = "m";\n  platforms = "p";\n  maintainers = [ ];\n  hash = "x";\n  cargoHash = "y";\n};\n'
        with tempfile.TemporaryDirectory() as scratch:
            root = overlay_repo_root(Path(scratch), "packaging/nix")
            self.write_nix(root, text)
            with mock.patch.object(checks, "REPO_ROOT", root):
                problems = checks.nixpkgs_problems("9.9.9")
        self.assertTrue(any("version" in p for p in problems), problems)

    def test_when_the_nixpkgs_template_has_no_meta_block_it_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            root = overlay_repo_root(Path(scratch), "packaging/nix")
            self.write_nix(root, 'version = "1.2.0";\n')
            with mock.patch.object(checks, "REPO_ROOT", root):
                problems = checks.nixpkgs_problems("1.2.0")
        self.assertIn(f"{checks.NIX_PACKAGE} has no `meta = {{` block", problems)


class PackageRuleTest(unittest.TestCase):
    def test_when_a_snap_name_has_a_double_hyphen_or_is_too_long_it_is_refused(self) -> None:
        self.assertTrue(checks.SNAP_NAME.match("chordsketch"))
        self.assertFalse(checks.SNAP_NAME.match("chord--sketch"))
        self.assertFalse(checks.SNAP_NAME.match("a" * 41))
        self.assertFalse(checks.SNAP_NAME.match("1234"))

    def test_when_an_aur_pkgver_has_a_hyphen_it_is_refused(self) -> None:
        self.assertTrue(checks.AUR_PKGVER.match("1.2.0"))
        self.assertFalse(checks.AUR_PKGVER.match("1.2.0-rc1"))

    def test_when_an_aur_package_without_build_is_not_named_bin_it_is_reported(self) -> None:
        pkgbuild = "pkgname=chordsketch\npackage() {\n    install -Dm755 chordsketch x\n}\n"
        self.assertEqual(checks.aur_naming_problems("chordsketch", pkgbuild), ["chordsketch/PKGBUILD repackages a prebuilt binary, which the AUR wants under a -bin name"])
        self.assertEqual(checks.aur_naming_problems("chordsketch-bin", pkgbuild), [])

    def test_when_an_aur_package_that_builds_from_source_is_named_bin_it_is_reported(self) -> None:
        pkgbuild = "pkgname=chordsketch-bin\nbuild() {\n    cargo build\n}\npackage() {\n    true\n}\n"
        self.assertEqual(checks.aur_naming_problems("chordsketch-bin", pkgbuild), ["chordsketch-bin/PKGBUILD builds from source, but its name ends in -bin"])
        self.assertEqual(checks.aur_naming_problems("chordsketch", pkgbuild), [])

    def test_when_the_aur_container_refreshes_the_sync_databases_it_upgrades_the_whole_system(self) -> None:
        # `pacman -Sy` followed by an install is a partial upgrade. It broke
        # `makepkg -s` once the repositories moved to openssl 4 while the
        # image still linked curl, pacman and sudo against openssl 3.
        scratch = Path(tempfile.mkdtemp())
        (scratch / "chordsketch-1.2.0.tar.gz").write_bytes(b"archive")
        outputs = {f"aur/{pkg}/{name}": "" for pkg in checks.AUR_PACKAGES for name in ("PKGBUILD", ".SRCINFO")}
        scripts: list[str] = []

        def runner(cmd: list[str], cwd: Path, env: dict[str, str] | None = None) -> checks.subprocess.CompletedProcess[str]:
            if cmd[:2] == ["docker", "run"]:
                scripts.append(cmd[-1])
                (scratch / "namcap.txt").write_text("")
            return checks.subprocess.CompletedProcess(cmd, 0, "")

        with mock.patch.object(checks, "generated", return_value=(outputs, [], scratch)):
            checks.aur_problems("1.2.0", runner=runner)

        self.assertEqual(len(scripts), 1)
        refreshes = [flags for flags in re.findall(r"pacman -(S\w*)", scripts[0]) if "y" in flags]
        self.assertNotEqual(refreshes, [], "the container never refreshes the sync databases")
        for flags in refreshes:
            self.assertIn("u", flags, f"`pacman -{flags}` refreshes the databases without upgrading the system")

    def test_when_a_pkgbuild_uses_shell_variables_they_are_expanded_for_the_url_check(self) -> None:
        text = 'source=("https://example/v${pkgver}/x-${CARCH}.tar.gz")'
        self.assertEqual(checks.expand_shell_variables(text, {"pkgver": "1.2.0", "CARCH": "x86_64"}), 'source=("https://example/v1.2.0/x-x86_64.tar.gz")')


class FlathubTest(unittest.TestCase):
    def test_a_silence_in_the_build_output_is_reported_with_its_length(self):
        output = "100 Building module chordsketch\n101 Compiling a\n221 Compiling b\n222 Committing stage build"
        report = checks.flatpak_slow_steps(output)
        self.assertIn("122 s from its first line to its last", report)
        self.assertIn("  120 s after: Compiling a", report)
        self.assertNotIn("Building module", report.split("\n", 1)[1])

    def test_a_progress_meter_redrawn_with_carriage_returns_is_one_line_of_the_build_output(self):
        output = "1796872600 Downloading\n1796872601   0  1M\r 50  1M\r100  1M\n1796872602 Compiling a\n1796872722 Committing stage build"
        report = checks.flatpak_slow_steps(output).split("\n")
        self.assertEqual(report[0], "flatpak-builder: 122 s from its first line to its last")
        self.assertEqual([row.strip() for row in report[1:]], ["120 s after: Compiling a"])

    def test_a_build_file_with_a_redrawn_progress_meter_is_read_as_one_stamped_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "build.txt"
            path.write_bytes(b"1796872600 Downloading\n1796872601   0  1M\r 50  1M\r100  1M\n1796872602 Compiling a\n1796872722 Committing stage build\n")
            report = checks.flatpak_slow_steps(checks.read_flatpak_build_output(path)).split("\n")
        self.assertEqual([row.strip() for row in report[1:]], ["120 s after: Compiling a"])

    def test_a_build_without_stamped_lines_says_it_printed_nothing(self):
        self.assertEqual(checks.flatpak_slow_steps(""), "flatpak-builder printed nothing")

    def test_the_stamp_is_dropped_before_the_build_output_is_shown_as_a_failure(self):
        self.assertEqual(checks.flatpak_unstamped("100 error: boom\n101 caused by x"), "error: boom\ncaused by x")

    def test_when_flatpak_builder_lint_prints_no_report_there_is_no_problem(self) -> None:
        self.assertEqual(checks.flatpak_lint_problems("manifest", "", 0), [])

    def test_when_flatpak_builder_lint_reports_errors_and_warnings_each_is_a_problem(self) -> None:
        report = 'fatal: not a git repository\n{\n  "errors": ["finish-args-home-filesystem-access"],\n  "warnings": ["runtime-is-eol-org.gnome.Platform-48"]\n}\n'
        self.assertEqual(
            checks.flatpak_lint_problems("repo", report, 1),
            [
                "flatpak-builder-lint repo error: finish-args-home-filesystem-access",
                "flatpak-builder-lint repo warning: runtime-is-eol-org.gnome.Platform-48",
            ],
        )

    def test_when_a_newer_runtime_lacks_an_sdk_extension_the_manifest_needs_its_update_warning_is_not_a_problem(self) -> None:
        report = '{"warnings": ["runtime-update-available-to-org.gnome.Platform-51"]}'
        blockers = {"51": ["org.freedesktop.Sdk.Extension.node24//26.08"]}
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(checks.flatpak_lint_problems("repo", report, 0, blockers), [])
        self.assertIn("org.freedesktop.Sdk.Extension.node24//26.08", out.getvalue())

    def test_when_a_newer_runtime_has_every_sdk_extension_its_update_warning_is_a_problem(self) -> None:
        report = '{"warnings": ["runtime-update-available-to-org.gnome.Platform-51"]}'
        self.assertEqual(
            checks.flatpak_lint_problems("repo", report, 0, {}),
            ["flatpak-builder-lint repo warning: runtime-update-available-to-org.gnome.Platform-51"],
        )

    def test_when_the_blocked_runtime_is_not_the_one_the_warning_names_the_warning_is_a_problem(self) -> None:
        report = '{"warnings": ["runtime-update-available-to-org.gnome.Platform-52"]}'
        blockers = {"51": ["org.freedesktop.Sdk.Extension.node24//26.08"]}
        self.assertEqual(
            checks.flatpak_lint_problems("repo", report, 0, blockers),
            ["flatpak-builder-lint repo warning: runtime-update-available-to-org.gnome.Platform-52"],
        )

    def test_when_the_probe_reports_missing_extensions_they_are_grouped_by_runtime_version(self) -> None:
        output = "51 org.freedesktop.Sdk.Extension.node24//26.08\n51 org.freedesktop.Sdk.Extension.llvm22//26.08\n\n"
        self.assertEqual(
            checks.flatpak_runtime_update_blockers(output),
            {"51": ["org.freedesktop.Sdk.Extension.node24//26.08", "org.freedesktop.Sdk.Extension.llvm22//26.08"]},
        )

    def test_when_the_manifest_lists_sdk_extensions_they_are_read_in_order(self) -> None:
        manifest = "runtime: org.gnome.Platform\nsdk-extensions:\n  - org.freedesktop.Sdk.Extension.node24\n  - org.freedesktop.Sdk.Extension.llvm22\ncommand: x\n"
        self.assertEqual(checks.flatpak_sdk_extensions(manifest), ["org.freedesktop.Sdk.Extension.node24", "org.freedesktop.Sdk.Extension.llvm22"])

    def test_when_the_shipped_manifest_is_read_its_sdk_extensions_are_found(self) -> None:
        manifest = (checks.REPO_ROOT / "packaging/flatpak" / f"{checks.FLATPAK_APP_ID}.yml").read_text()
        self.assertIn("org.freedesktop.Sdk.Extension.node24", checks.flatpak_sdk_extensions(manifest))

    def test_when_flatpak_builder_lint_explains_a_finding_the_explanation_is_in_the_problem(self) -> None:
        report = '{"errors": ["appid-url-not-reachable"], "info": ["appid-url-not-reachable: Tried https://example.org | Status: 403"]}'
        self.assertEqual(
            checks.flatpak_lint_problems("manifest", report, 1),
            ["flatpak-builder-lint manifest error: appid-url-not-reachable — Tried https://example.org | Status: 403"],
        )

    def test_when_flatpak_builder_lint_explanation_is_long_it_is_cut_at_200_characters(self) -> None:
        body = "x" * 500
        report = json.dumps({"errors": ["appid-url-not-reachable"], "info": [f"appid-url-not-reachable: Status: 403 | {body}"]})
        problems = checks.flatpak_lint_problems("manifest", report, 1)
        self.assertEqual(len(problems), 1)
        detail = problems[0].split(" — ", 1)[1]
        self.assertEqual(len(detail), 201)  # 200 chars + the trailing ellipsis
        self.assertTrue(detail.endswith("…"))
        self.assertNotIn("x" * 500, detail)

    def test_when_flatpak_builder_lint_fails_without_a_report_its_output_is_the_problem(self) -> None:
        problems = checks.flatpak_lint_problems("manifest", "Traceback (most recent call last):\nOSError", 1)
        self.assertEqual(len(problems), 1)
        self.assertIn("OSError", problems[0])

    def test_when_the_app_sets_its_title_after_startup_the_launch_has_no_problem(self) -> None:
        self.assertEqual(checks.flatpak_launch_problems(["chordsketch-desktop", "Untitled — ChordSketch"]), [])

    def test_when_the_app_shows_the_startup_failure_dialog_the_launch_fails(self) -> None:
        problems = checks.flatpak_launch_problems(["ChordSketch", "ChordSketch failed to start"])
        self.assertEqual(problems, ['the Flatpak shows "ChordSketch failed to start" on launch'])

    def test_when_the_app_never_finishes_startup_the_launch_fails_naming_its_windows(self) -> None:
        problems = checks.flatpak_launch_problems(["chordsketch-desktop", "ChordSketch"])
        self.assertEqual(len(problems), 1)
        self.assertIn("'ChordSketch'", problems[0])


class PackagingScopeTest(unittest.TestCase):
    """Which pull requests run the publish checks before the merge queue does."""

    def test_when_a_change_touches_only_source_and_docs_no_publish_check_runs(self) -> None:
        changes = {"crates/chordpro/src/parser.rs": 4000, "docs/guide.md": 900, "README.md": None}
        self.assertEqual(checks.packaging_reasons(changes), [])

    def test_when_a_nested_package_manifest_changes_the_publish_checks_run(self) -> None:
        reasons = checks.packaging_reasons({"packages/react/package.json": 800, "crates/wasm/Cargo.toml": 600})
        self.assertEqual(len(reasons), 2, reasons)
        self.assertIn("`package.json`", reasons[1])
        self.assertIn("`Cargo.toml`", reasons[0])

    def test_when_a_workflow_or_composite_action_changes_the_publish_checks_run(self) -> None:
        for path in (".github/workflows/post-release.yml", ".github/actions/rust-cache/action.yml"):
            with self.subTest(path=path):
                self.assertNotEqual(checks.packaging_reasons({path: 100}), [])

    def test_when_a_file_only_shares_a_directory_name_with_a_packaging_path_no_publish_check_runs(self) -> None:
        changes = {"docs/packaging/notes.md": 100, "tests/scripts/helper.sh": 100, ".github/workflows/ci.yml": 100}
        self.assertEqual(checks.packaging_reasons(changes), [])

    def test_when_a_change_adds_a_file_over_the_large_file_limit_anywhere_the_publish_checks_run(self) -> None:
        reasons = checks.packaging_reasons({"crates/render-pdf/tests/fixtures/big.pdf": 2 * MIB})
        self.assertEqual(len(reasons), 1, reasons)
        self.assertIn("2.0 MiB", reasons[0])

    def test_when_a_change_deletes_a_file_outside_the_packaging_paths_no_publish_check_runs(self) -> None:
        self.assertEqual(checks.packaging_reasons({"crates/render-pdf/tests/fixtures/big.pdf": None}), [])

    def test_every_workflow_and_action_publishable_yml_reaches_is_a_packaging_path(self) -> None:
        # Follow `uses: ./...` from publishable.yml through the workflows and
        # composite actions it calls, so a job that starts using another local
        # action cannot skip a pull request that changes that action.
        pending, seen = [".github/workflows/publishable.yml"], set()
        while pending:
            path = pending.pop()
            if path in seen:
                continue
            seen.add(path)
            for used in re.findall(r"uses: \./(\S+)", (checks.REPO_ROOT / path).read_text()):
                pending.append(used if used.endswith(".yml") else f"{used}/action.yml")
        self.assertGreater(len(seen), 5, seen)
        for path in sorted(seen):
            with self.subTest(path=path):
                self.assertNotEqual(checks.packaging_reasons({path: 0}), [], f"publishable.yml reaches {path}")

    def test_every_packaging_path_matches_a_file_in_the_tree(self) -> None:
        tracked = checks.subprocess.run(
            ["git", "ls-files", "-z"], cwd=checks.REPO_ROOT, check=True, text=True, stdout=checks.subprocess.PIPE
        ).stdout.split("\0")
        for pattern in checks.PACKAGING_PATHS:
            with self.subTest(pattern=pattern):
                self.assertTrue(
                    any(checks.packaging_path_matches(path, pattern) for path in tracked if path),
                    f"no tracked file matches `{pattern}`",
                )

    def test_when_head_changes_and_deletes_files_changed_files_reports_each_with_its_new_size(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            repo = Path(scratch)

            def git(*args: str) -> None:
                checks.subprocess.run(
                    ["git", "-c", "user.name=t", "-c", "user.email=t@invalid", *args], cwd=repo, check=True, stdout=checks.subprocess.DEVNULL
                )

            git("init", "-q")
            (repo / "kept.txt").write_text("a")
            (repo / "gone.txt").write_text("b")
            git("add", ".")
            git("commit", "-q", "-m", "base")
            (repo / "kept.txt").write_text("abc")
            (repo / "gone.txt").unlink()
            (repo / "dir with space").mkdir()
            (repo / "dir with space" / "new[1].bin").write_bytes(b"x" * 10)
            git("add", "-A")
            git("commit", "-q", "-m", "head")
            self.assertEqual(
                checks.changed_files("HEAD^", tree=repo),
                {"kept.txt": 3, "gone.txt": None, "dir with space/new[1].bin": 10},
            )

    def test_when_the_base_revision_is_unknown_changed_files_raises_instead_of_reporting_no_change(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            checks.subprocess.run(["git", "init", "-q"], cwd=scratch, check=True)
            with self.assertRaises(checks.subprocess.CalledProcessError):
                checks.changed_files("no-such-revision", tree=Path(scratch))


@unittest.skipUnless(shutil.which("npm"), "npm is not on PATH")
class NpmDryRunTest(unittest.TestCase):
    """Runs the real `npm publish --dry-run`; publishable.yml guarantees npm."""

    def pack(self, scratch: Path, url: str) -> Path:
        manifest = {
            "name": "@chordsketch/publish-check-fixture",
            "version": "0.0.0",
            "description": "fixture",
            "license": "MIT",
            "main": "index.js",
            "repository": {"type": "git", "url": url},
        }
        tarball = scratch / "chordsketch-publish-check-fixture-0.0.0.tgz"
        write_tarball(
            tarball,
            "package",
            {
                "package.json": json.dumps(manifest).encode(),
                "index.js": b"module.exports = 1;\n",
                "README.md": b"# fixture\n",
                "LICENSE": (checks.REPO_ROOT / "LICENSE").read_bytes(),
            },
        )
        return tarball

    def problems(self, url: str) -> list[str]:
        package = checks.NpmPackage("@chordsketch/publish-check-fixture", ".")
        quiet = lambda cmd, cwd, env=None: checks.subprocess.run(  # noqa: E731
            cmd, cwd=cwd, env={**checks.os.environ, **(env or {})}, text=True, stdout=checks.subprocess.PIPE, stderr=checks.subprocess.STDOUT
        )
        with tempfile.TemporaryDirectory() as scratch:
            return checks.npm_tarball_problems(package, self.pack(Path(scratch), url), {}, quiet, lambda n, s: True)

    def test_when_repository_url_is_not_in_npms_canonical_form_the_dry_run_warning_fails_the_check(self) -> None:
        problems = self.problems("https://github.com/koedame/chordsketch.git")
        self.assertTrue(any("repository.url" in p or "auto-corrected" in p for p in problems), problems)

    def test_when_repository_url_is_canonical_the_dry_run_passes(self) -> None:
        self.assertEqual(self.problems("git+https://github.com/koedame/chordsketch.git"), [])


class SwiftPackageProblemsTest(unittest.TestCase):
    """The manifest a consumer resolves from the tag has to be pinned for the version being released."""

    SHA = "c" * 64

    def manifest(self, version: str, checksum: str | None = None) -> str:
        return (
            "let package = Package(targets: [\n"
            '        .binaryTarget(\n            name: "chordsketchFFI",\n'
            f'            url: "https://github.com/koedame/chordsketch/releases/download/v{version}/chordsketch-xcframework.zip",\n'
            f'            checksum: "{checksum or self.SHA}"\n        ),\n])\n'
        )

    def problems(self, text: str, *, bindings: bool = True, dumped_checksum: str | None = None, dump_fails: bool = False) -> list[str]:
        def runner(cmd, cwd, env=None):
            if dump_fails:
                return checks.subprocess.CompletedProcess(cmd, 1, "error: bad manifest")
            manifest = {"targets": [{"type": "binary", "checksum": dumped_checksum or self.SHA}]}
            return checks.subprocess.CompletedProcess(cmd, 0, json.dumps(manifest))

        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "Package.swift").write_text(text)
            if bindings:
                sources = root / "packages/swift/Sources/ChordSketch"
                sources.mkdir(parents=True)
                (sources / "chordsketch.swift").write_text("// generated\n")
            with mock.patch.object(checks, "REPO_ROOT", root):
                return checks.swift_package_problems("0.8.0", runner)

    def test_when_the_manifest_is_pinned_to_this_version_with_its_bindings_committed_there_is_no_problem(self) -> None:
        self.assertEqual(self.problems(self.manifest("0.8.0")), [])

    def test_when_the_manifest_still_names_the_previous_release_the_pin_is_asked_for(self) -> None:
        problems = self.problems(self.manifest("0.7.0"))
        self.assertTrue(any("-f pin=0.8.0" in p for p in problems), problems)

    def test_when_the_checksum_is_not_a_sha256_it_is_a_problem(self) -> None:
        problems = self.problems(self.manifest("0.8.0", "abc"), dumped_checksum="abc")
        self.assertTrue(any("not a SHA-256" in p for p in problems), problems)

    def test_when_the_bindings_are_not_committed_it_is_a_problem(self) -> None:
        problems = self.problems(self.manifest("0.8.0"), bindings=False)
        self.assertTrue(any("chordsketch.swift is missing" in p for p in problems), problems)

    def test_when_swiftpm_cannot_read_the_manifest_it_is_a_problem(self) -> None:
        problems = self.problems(self.manifest("0.8.0"), dump_fails=True)
        self.assertTrue(any("cannot read Package.swift" in p for p in problems), problems)

    def test_when_swiftpm_reads_another_checksum_than_the_one_pinned_it_is_a_problem(self) -> None:
        problems = self.problems(self.manifest("0.8.0"), dumped_checksum="d" * 64)
        self.assertTrue(any("pinned checksum" in p for p in problems), problems)


@unittest.skipUnless(shutil.which("zip"), "the release step zips with `zip`")
class XcframeworkArchiveTest(unittest.TestCase):
    """The XCFramework zip is the binary SwiftPM downloads, so it carries the notice and the MIT text."""

    def test_when_the_release_step_zips_the_framework_with_the_license_and_the_third_party_notice_there_is_no_problem(self) -> None:
        self.assertEqual(checks.xcframework_archive_problems(), [])

    def test_when_the_release_step_leaves_the_third_party_notice_out_it_is_a_problem(self) -> None:
        def runner(cmd, cwd, env=None):
            script = Path(cmd[-1])
            script.write_text(script.read_text().replace(f" {checks.THIRD_PARTY_NOTICE}", ""))
            return checks.run(cmd, cwd, env)

        problems = checks.xcframework_archive_problems(runner)
        self.assertEqual(len(problems), 1)
        self.assertIn(checks.THIRD_PARTY_NOTICE, problems[0])

    def test_when_the_release_step_leaves_the_license_out_it_is_a_problem(self) -> None:
        def runner(cmd, cwd, env=None):
            script = Path(cmd[-1])
            script.write_text(script.read_text().replace(" LICENSE", ""))
            return checks.run(cmd, cwd, env)

        problems = checks.xcframework_archive_problems(runner)
        self.assertEqual(len(problems), 1)
        self.assertIn("`LICENSE`", problems[0])

    def test_when_the_release_step_leaves_the_framework_out_it_is_a_problem(self) -> None:
        def runner(cmd, cwd, env=None):
            script = Path(cmd[-1])
            script.write_text(script.read_text().replace(" chordsketchFFI.xcframework", ""))
            return checks.run(cmd, cwd, env)

        problems = checks.xcframework_archive_problems(runner)
        self.assertTrue(any("no chordsketchFFI.xcframework at its root" in p for p in problems), problems)


class RunGradleTest(unittest.TestCase):
    """plugins.gradle.org fails now and then for files that exist; the checks must not fail with it."""

    TOO_MANY_REQUESTS = "> Could not GET 'https://repo.maven.apache.org/maven2/org/jetbrains/kotlin/kotlin-gradle-plugins-bom/1.9.25/x.pom'. Received status code 429 from server: Too Many Requests"
    FETCH_FAILURE = "Plugin [id: 'com.vanniktech.maven.publish', version: '0.30.0'] was not found in any of the following sources:"

    def run_with(self, outputs: list[tuple[int, str]]) -> tuple[checks.subprocess.CompletedProcess, int, list[float]]:
        calls = self.calls = []
        pauses: list[float] = []

        def runner(cmd, cwd, env=None):
            calls.append(cmd)
            code, out = outputs[len(calls) - 1]
            return checks.subprocess.CompletedProcess(cmd, code, out)

        result = checks.run_gradle(runner, ["./gradlew", "build"], Path("."), sleep=pauses.append)
        return result, len(calls), pauses

    def test_when_the_first_fetch_fails_and_the_second_works_the_build_passes(self) -> None:
        result, calls, pauses = self.run_with([(1, self.FETCH_FAILURE), (0, "BUILD SUCCESSFUL")])
        self.assertEqual((result.returncode, calls, len(pauses)), (0, 2, 1))

    def test_when_a_file_was_not_found_gradle_is_told_to_ask_the_repository_again(self) -> None:
        self.run_with([(1, self.FETCH_FAILURE), (0, "BUILD SUCCESSFUL")])
        self.assertEqual([c.count("--refresh-dependencies") for c in self.calls], [0, 1])

    def test_when_the_repository_answered_too_many_requests_gradle_keeps_what_it_has_cached(self) -> None:
        self.run_with([(1, self.TOO_MANY_REQUESTS)] * 2 + [(0, "BUILD SUCCESSFUL")])
        self.assertEqual([c.count("--refresh-dependencies") for c in self.calls], [0, 0, 0])

    def test_when_the_repository_keeps_answering_too_many_requests_each_wait_is_longer(self) -> None:
        result, calls, pauses = self.run_with([(1, self.TOO_MANY_REQUESTS)] * checks.GRADLE_ATTEMPTS)
        self.assertEqual((result.returncode, calls, pauses), (1, checks.GRADLE_ATTEMPTS, [30, 60, 90, 120]))

    def test_when_every_attempt_fails_fetching_the_last_failure_is_returned(self) -> None:
        result, calls, _ = self.run_with([(1, self.FETCH_FAILURE)] * checks.GRADLE_ATTEMPTS)
        self.assertEqual((result.returncode, calls), (1, checks.GRADLE_ATTEMPTS))

    def test_when_the_build_fails_for_another_reason_it_is_not_run_again(self) -> None:
        result, calls, pauses = self.run_with([(1, "e: Unresolved reference: foo")])
        self.assertEqual((result.returncode, calls, pauses), (1, 1, []))

    def test_when_the_build_passes_it_is_run_once(self) -> None:
        _, calls, _ = self.run_with([(0, "BUILD SUCCESSFUL")])
        self.assertEqual(calls, 1)


class FetchMavenFileTest(unittest.TestCase):
    """Maven Central refuses a runner's shared address for minutes at a time; a download must outwait that."""

    URL = "https://repo1.maven.org/maven2/org/jetbrains/kotlin/kotlin-stdlib/1.9.25/kotlin-stdlib-1.9.25.jar"

    @staticmethod
    def refusal(code: int, retry_after: str | None = None) -> checks.urllib.error.HTTPError:
        headers = {"Retry-After": retry_after} if retry_after else {}
        return checks.urllib.error.HTTPError("https://repo1.maven.org/", code, "refused", headers, None)  # type: ignore[arg-type]

    def fetch(self, answers: list[object], limit: int = 100) -> tuple[bytes | OSError, int, list[float]]:
        answers = list(answers)
        asked: list[str] = []
        pauses: list[float] = []

        def urlopen(url: str, timeout: float) -> io.BytesIO:
            asked.append(url)
            answer = answers.pop(0)
            if isinstance(answer, BaseException):
                raise answer
            return io.BytesIO(answer)  # type: ignore[arg-type]

        with mock.patch.object(checks.urllib.request, "urlopen", urlopen), contextlib.redirect_stdout(io.StringIO()):
            try:
                result: bytes | OSError = checks.fetch_maven_file(self.URL, limit, sleep=pauses.append)
            except OSError as exc:
                result = exc
        return result, len(asked), pauses

    def test_when_maven_central_answers_the_file_is_asked_for_once(self) -> None:
        result, asked, pauses = self.fetch([b"jar"])
        self.assertEqual((result, asked, pauses), (b"jar", 1, []))

    def test_when_the_first_answer_is_too_many_requests_the_file_is_asked_for_again_after_a_wait(self) -> None:
        result, asked, pauses = self.fetch([self.refusal(429), b"jar"])
        self.assertEqual((result, asked, pauses), (b"jar", 2, [checks.MAVEN_FETCH_WAIT]))

    def test_when_the_answer_names_a_longer_wait_the_next_ask_waits_that_long(self) -> None:
        _, _, pauses = self.fetch([self.refusal(429, "90"), b"jar"])
        self.assertEqual(pauses, [90])

    def test_when_the_answer_names_an_unreasonably_long_wait_the_wait_is_capped(self) -> None:
        _, _, pauses = self.fetch([self.refusal(429, "86400"), b"jar"])
        self.assertEqual(pauses, [checks.MAVEN_FETCH_RETRY_AFTER_MAX])

    def test_when_a_connection_drops_or_the_server_fails_the_file_is_asked_for_again(self) -> None:
        result, asked, _ = self.fetch([TimeoutError("timed out"), self.refusal(503), b"jar"])
        self.assertEqual((result, asked), (b"jar", 3))

    def test_when_maven_central_keeps_refusing_each_wait_is_longer_and_the_last_refusal_is_raised(self) -> None:
        result, asked, pauses = self.fetch([self.refusal(429)] * checks.MAVEN_FETCH_ATTEMPTS)
        self.assertIsInstance(result, checks.urllib.error.HTTPError)
        self.assertEqual((asked, pauses), (checks.MAVEN_FETCH_ATTEMPTS, [30, 60, 90, 120]))

    def test_when_the_file_is_not_there_it_is_not_asked_for_again(self) -> None:
        result, asked, pauses = self.fetch([self.refusal(404)])
        self.assertIsInstance(result, checks.urllib.error.HTTPError)
        self.assertEqual((asked, pauses), (1, []))

    def test_when_the_file_is_larger_than_the_limit_one_byte_more_than_the_limit_is_returned(self) -> None:
        result, _, _ = self.fetch([b"x" * 500], limit=100)
        self.assertEqual(len(result), 101)  # type: ignore[arg-type]


class MavenDependencyTest(unittest.TestCase):
    """Gradle has just resolved the same files from Maven Central; asking again only invites a refusal."""

    COORDINATES = ("org.jetbrains.kotlin", "kotlin-stdlib", "1.9.25")

    def dependency(self, cached: dict[str, bytes], limit: int = 100) -> tuple[bytes, list[str]]:
        asked: list[str] = []

        def fetch(url: str, limit: int) -> bytes:
            asked.append(url)
            return b"downloaded"

        with tempfile.TemporaryDirectory() as home, mock.patch.dict(checks.os.environ, {"GRADLE_USER_HOME": home}), mock.patch.object(checks, "fetch_maven_file", fetch):
            for path, data in cached.items():
                target = Path(home) / "caches/modules-2/files-2.1" / path
                target.parent.mkdir(parents=True)
                target.write_bytes(data)
            return checks.maven_dependency(*self.COORDINATES, limit), asked

    def test_when_gradle_resolved_the_jar_maven_central_is_not_asked(self) -> None:
        cached = {"org.jetbrains.kotlin/kotlin-stdlib/1.9.25/abc/kotlin-stdlib-1.9.25.jar": b"resolved"}
        self.assertEqual(self.dependency(cached), (b"resolved", []))

    def test_when_gradle_resolved_only_another_version_or_file_maven_central_is_asked(self) -> None:
        cached = {
            "org.jetbrains.kotlin/kotlin-stdlib/1.9.24/abc/kotlin-stdlib-1.9.24.jar": b"older",
            "org.jetbrains.kotlin/kotlin-stdlib/1.9.25/def/kotlin-stdlib-1.9.25.pom": b"pom",
        }
        data, asked = self.dependency(cached)
        self.assertEqual((data, asked), (b"downloaded", ["https://repo1.maven.org/maven2/org/jetbrains/kotlin/kotlin-stdlib/1.9.25/kotlin-stdlib-1.9.25.jar"]))

    def test_when_the_resolved_jar_is_larger_than_the_limit_one_byte_more_than_the_limit_is_returned(self) -> None:
        cached = {"org.jetbrains.kotlin/kotlin-stdlib/1.9.25/abc/kotlin-stdlib-1.9.25.jar": b"x" * 500}
        data, _ = self.dependency(cached)
        self.assertEqual(len(data), 101)


class JetbrainsNameProblemsTest(unittest.TestCase):
    """The Marketplace approval guidelines bound <name> tighter than plugin.xml's own schema."""

    @staticmethod
    def runner(cmd, cwd, env=None):
        return checks.subprocess.CompletedProcess(cmd, 0, "")

    def problems(self, name: str, *, license: bool = True) -> list[str]:
        plugin_xml = (
            "<idea-plugin><id>me.koeda.chordsketch</id>"
            f"<name>{name}</name>"
            "<version>0.1.0</version>"
            "<vendor>koedame</vendor><description>d</description>"
            '<idea-version since-build="241"/></idea-plugin>'
        ).encode()
        jar = io.BytesIO()
        with zipfile.ZipFile(jar, "w") as archive:
            archive.writestr("META-INF/plugin.xml", plugin_xml)
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "LICENSE").write_bytes(MIT_TEXT)
            distributions = root / checks.JETBRAINS_DIR / "build/distributions"
            distributions.mkdir(parents=True)
            with zipfile.ZipFile(distributions / "chordsketch-0.1.0.zip", "w") as outer:
                outer.writestr("chordsketch/lib/chordsketch.jar", jar.getvalue())
                if license:
                    outer.writestr("chordsketch/LICENSE", MIT_TEXT)
            with mock.patch.object(checks, "REPO_ROOT", root):
                return checks.jetbrains_problems(self.runner)

    def test_when_the_name_is_within_limits_and_free_of_forbidden_words_there_is_no_problem(self) -> None:
        self.assertEqual(self.problems("ChordSketch"), [])

    def test_when_the_plugin_zip_lacks_the_license_text_it_is_a_problem(self) -> None:
        problems = self.problems("ChordSketch", license=False)
        self.assertEqual(len(problems), 1)
        self.assertIn("chordsketch/LICENSE", problems[0])

    def test_when_the_name_is_over_30_characters_it_is_a_problem(self) -> None:
        problems = self.problems("A" * 31)
        self.assertTrue(any("over the Marketplace's 30 characters" in p for p in problems), problems)

    def test_when_the_name_contains_a_forbidden_word_it_is_a_problem(self) -> None:
        problems = self.problems("ChordSketch IntelliJ Plugin")
        self.assertTrue(any("contains 'Plugin', 'IntelliJ' or 'JetBrains'" in p for p in problems), problems)


if __name__ == "__main__":
    unittest.main()
