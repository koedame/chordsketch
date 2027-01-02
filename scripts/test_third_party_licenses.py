#!/usr/bin/env python3
"""Tests for `third-party-licenses.py`.

The cases build lock-file fragments and crate metadata by hand, so they need
neither cargo-about nor `npm ci`. One smoke test asserts that the real
`about.toml` and `deny.toml` still accept the same licenses.
"""
from __future__ import annotations

import contextlib
import hashlib
import importlib.util
import io
import json
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS_DIR))

_spec = importlib.util.spec_from_file_location(
    "third_party_licenses", SCRIPTS_DIR / "third-party-licenses.py"
)
assert _spec is not None and _spec.loader is not None
tpl = importlib.util.module_from_spec(_spec)
sys.modules["third_party_licenses"] = tpl
_spec.loader.exec_module(tpl)

MIT_TEMPLATE = "MIT License\n\nCopyright (c) <year> <copyright holders>\n\nPermission is hereby granted"


class FillPlaceholderTest(unittest.TestCase):
    def test_license_template_without_a_holder_takes_the_manifest_authors(self):
        crate = {"name": "phf", "version": "0.8.0", "authors": ["Steven Fackler <sfackler@gmail.com>"]}
        text = tpl.fill_placeholder(MIT_TEMPLATE, crate)
        self.assertIn("Copyright (c) Steven Fackler\n", text)
        self.assertNotIn("<", text)

    def test_every_author_is_named_and_no_email_address_is_copied(self):
        crate = {
            "name": "dlopen2",
            "version": "0.8.2",
            "authors": ["A One <a@example.com>", "B Two <b@example.com>"],
        }
        text = tpl.fill_placeholder(MIT_TEMPLATE, crate)
        self.assertIn("Copyright (c) A One, B Two\n", text)
        self.assertNotIn("example.com", text)

    def test_crate_without_authors_is_credited_to_its_repository(self):
        crate = {"name": "dpi", "version": "0.1.2", "authors": [], "repository": "https://github.com/rust-windowing/winit"}
        text = tpl.fill_placeholder(MIT_TEMPLATE, crate)
        self.assertIn("Copyright (c) The dpi authors (https://github.com/rust-windowing/winit)", text)

    def test_bsd_template_keeps_its_closing_full_stop(self):
        crate = {"name": "brotli", "version": "8.0.2", "authors": ["The Brotli Authors"]}
        text = tpl.fill_placeholder("Copyright (c) <year> <owner>.\n\nRedistribution", crate)
        self.assertTrue(text.startswith("Copyright (c) The Brotli Authors.\n"))

    def test_text_that_already_names_its_holder_is_left_alone(self):
        text = "Copyright (c) 2014 Alex Crichton\n\nPermission is hereby granted"
        self.assertEqual(tpl.fill_placeholder(text, {"name": "cc", "version": "1"}), text)


APACHE = (
    "Apache License\n Version 2.0\n\nAPPENDIX: How to apply the Apache License to your work.\n\n"
    "   Copyright {line}\n\n   Licensed under the Apache License, Version 2.0\n"
)


class SplitApacheNoticeTest(unittest.TestCase):
    def test_a_crates_own_appendix_line_is_replaced_by_the_standard_one_and_returned(self):
        text, own = tpl.split_apache_notice(APACHE.format(line="2023 Jacob Pratt et al."))
        self.assertEqual(own, "Copyright 2023 Jacob Pratt et al.")
        self.assertEqual(text, APACHE.format(line="[yyyy] [name of copyright owner]"))

    def test_two_crates_that_differ_only_in_that_line_end_up_with_the_same_text(self):
        a, _ = tpl.split_apache_notice(APACHE.format(line="2023 A"))
        b, _ = tpl.split_apache_notice(APACHE.format(line="2024 B"))
        self.assertEqual(a, b)

    def test_the_standard_line_is_left_alone_and_names_no_one(self):
        standard = APACHE.format(line="[yyyy] [name of copyright owner]")
        self.assertEqual(tpl.split_apache_notice(standard), (standard, ""))

    def test_a_text_that_is_not_apache_is_left_alone(self):
        mit = "MIT License\n\nCopyright (c) 2014 Alex Crichton\n"
        self.assertEqual(tpl.split_apache_notice(mit), (mit, ""))

    def test_copyright_lines_after_the_appendix_stay_in_the_text(self):
        text = APACHE.format(line="2023 A") + "\n\nLicenses for support code\n\nCopyright (c) 2015 Google Inc.\n"
        split, own = tpl.split_apache_notice(text)
        self.assertEqual(own, "Copyright 2023 A")
        self.assertIn("Copyright (c) 2015 Google Inc.", split)


class CargoLockPackagesTest(unittest.TestCase):
    LOCK = """
[[package]]
name = "chordsketch"
version = "0.7.0"

[[package]]
name = "serde"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "abc"
"""

    def test_workspace_crates_are_not_third_party_packages(self):
        self.assertEqual(tpl.cargo_lock_packages(self.LOCK), [("serde", "1.0.0", "abc")])

    def test_bumping_only_the_workspace_version_does_not_change_the_list(self):
        bumped = self.LOCK.replace('version = "0.7.0"', 'version = "0.8.0"')
        self.assertEqual(tpl.cargo_lock_packages(bumped), tpl.cargo_lock_packages(self.LOCK))


class ResolveTest(unittest.TestCase):
    PACKAGES = {
        "": {},
        "node_modules/a": {},
        "node_modules/b": {},
        "node_modules/a/node_modules/b": {},
        "../react/node_modules/c": {},
    }

    def test_nested_copy_wins_over_the_hoisted_one(self):
        self.assertEqual(tpl.resolve(self.PACKAGES, "node_modules/a", "b"), "node_modules/a/node_modules/b")

    def test_lookup_walks_up_to_the_hoisted_copy(self):
        self.assertEqual(tpl.resolve(self.PACKAGES, "node_modules/b", "a"), "node_modules/a")

    def test_missing_package_is_none(self):
        self.assertIsNone(tpl.resolve(self.PACKAGES, "node_modules/a", "zzz"))


class NpmSelectionTest(unittest.TestCase):
    LOCK = {
        "packages": {
            "": {},
            "node_modules/react": {"version": "18", "dependencies": {"loose-envify": "^1"}},
            "node_modules/loose-envify": {"version": "1"},
            "node_modules/codemirror": {"version": "6"},
            "node_modules/vite": {"version": "6", "dependencies": {"rollup": "^4"}},
            "node_modules/rollup": {"version": "4", "optionalDependencies": {"@rollup/rollup-linux": "^4"}},
            "node_modules/@rollup/rollup-linux": {"version": "4", "os": ["linux"], "cpu": ["x64"]},
            "node_modules/@chordsketch/react": {"link": True, "resolved": "../react"},
            "../react": {"version": "0.7.0", "dependencies": {"codemirror": "^6"}},
        }
    }

    def names(self, selection):
        return sorted(tpl.package_name(k) for k in selection)

    def test_dev_surface_bundles_dev_dependencies_but_not_the_tooling(self):
        package = {"dependencies": {"react": "^18"}, "devDependencies": {"codemirror": "^6", "vite": "^6"}}
        selection = tpl.npm_selection("app", True, package, self.LOCK)
        self.assertEqual(self.names(selection), ["codemirror", "loose-envify", "react"])

    def test_runtime_only_surface_leaves_dev_dependencies_out(self):
        package = {"dependencies": {"react": "^18"}, "devDependencies": {"codemirror": "^6"}}
        selection = tpl.npm_selection("ext", False, package, self.LOCK)
        self.assertEqual(self.names(selection), ["loose-envify", "react"])

    def test_workspace_link_contributes_its_dependencies_but_is_not_listed(self):
        package = {"dependencies": {"@chordsketch/react": "file:../react"}}
        selection = tpl.npm_selection("ext", False, package, self.LOCK)
        self.assertEqual(self.names(selection), ["codemirror"])

    def test_platform_specific_optional_binaries_are_not_followed(self):
        package = {"dependencies": {"rollup": "^4"}}
        selection = tpl.npm_selection("app", False, package, self.LOCK)
        self.assertEqual(self.names(selection), ["rollup"])

    def test_dependency_missing_from_the_lock_file_stops_the_run(self):
        with self.assertRaises(SystemExit):
            tpl.npm_selection("app", False, {"dependencies": {"nope": "^1"}}, self.LOCK)


class NpmInstallTest(unittest.TestCase):
    def surfaces_without_node_modules(self):
        entry = {"version": "1.0.0"}
        return [(name, {"node_modules/x": entry}) for name in ("apps/desktop", "packages/playground", "packages/vscode-extension")]

    def test_several_surfaces_without_node_modules_are_all_named_in_one_failure(self):
        with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", Path(root)):
            with self.assertRaises(SystemExit) as raised:
                tpl.npm_licenses(self.surfaces_without_node_modules())
        message = str(raised.exception)
        for surface in ("apps/desktop", "packages/playground", "packages/vscode-extension"):
            self.assertIn(f"  {surface}: 1 package(s) not installed", message)

    def test_the_failure_lists_the_install_commands_with_react_before_the_surfaces(self):
        with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", Path(root)):
            with self.assertRaises(SystemExit) as raised:
                tpl.npm_licenses(self.surfaces_without_node_modules())
        commands = [l for l in str(raised.exception).splitlines() if l.startswith("(cd ")]
        self.assertEqual(
            [c.split()[1] for c in commands],
            ["packages/react", "apps/desktop", "packages/playground", "packages/vscode-extension"],
        )
        self.assertTrue(all("npm ci --ignore-scripts" in c for c in commands))

    def test_only_the_surfaces_that_lack_node_modules_are_listed(self):
        surfaces = self.surfaces_without_node_modules()
        with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", Path(root)):
            package = Path(root) / "apps/desktop/node_modules/x"
            package.mkdir(parents=True)
            (package / "package.json").write_text('{"name": "x", "version": "1.0.0", "license": "MIT", "author": "A"}')
            with self.assertRaises(SystemExit) as raised:
                tpl.npm_licenses(surfaces)
        message = str(raised.exception)
        self.assertNotIn("apps/desktop", message)
        self.assertIn("packages/playground", message)

    def test_install_runs_npm_ci_without_install_scripts_in_react_first_then_in_each_surface(self):
        calls = []
        with mock.patch.object(tpl, "ROOT", Path("/repo")):
            tpl.install_npm(run=lambda cmd, **kw: calls.append((cmd, kw["cwd"])))
        self.assertEqual(
            [str(cwd) for _, cwd in calls],
            ["/repo/packages/react", "/repo/apps/desktop", "/repo/packages/playground", "/repo/packages/vscode-extension"],
        )
        self.assertTrue(all("ci" in cmd and "--ignore-scripts" in cmd for cmd, _ in calls))

    def test_install_does_not_combine_with_check(self):
        for flags in (["--install", "--check"], ["--check", "--install"]):
            result = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / "third-party-licenses.py"), *flags],
                capture_output=True, text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("--install", result.stderr)


ACTION_PINNING = "runs:\n  steps:\n    - uses: taiki-e/install-action@0000 # v2\n      with:\n        tool: cargo-about@{version}\n"


class CargoAboutVersionTest(unittest.TestCase):
    def repo_with_pin(self, root: str, version: str = "1.2.3") -> Path:
        pin = Path(root) / tpl.CARGO_ABOUT_PIN
        pin.parent.mkdir(parents=True)
        pin.write_text(ACTION_PINNING.format(version=version), encoding="utf-8")
        return Path(root)

    def test_the_pinned_version_is_read_from_the_install_action(self):
        with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", self.repo_with_pin(root)):
            self.assertEqual(tpl.pinned_cargo_about(), "1.2.3")

    def test_an_install_action_that_names_no_exact_version_stops_the_run(self):
        for unpinned in ("cargo-about", "cargo-about@latest", "cargo-about@${{ inputs.version }}", "cargo-about@0.9"):
            with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", Path(root)):
                pin = Path(root) / tpl.CARGO_ABOUT_PIN
                pin.parent.mkdir(parents=True)
                pin.write_text(f"        tool: {unpinned}\n", encoding="utf-8")
                with self.assertRaises(SystemExit) as raised:
                    tpl.pinned_cargo_about()
            self.assertIn(tpl.CARGO_ABOUT_PIN, str(raised.exception))

    def test_the_installed_version_is_the_last_word_cargo_about_prints(self):
        run = lambda cmd, **kw: subprocess.CompletedProcess(cmd, 0, stdout="cargo-about 0.9.2\n", stderr="")
        self.assertEqual(tpl.installed_cargo_about(run=run), "0.9.2")

    def test_a_cargo_without_the_about_subcommand_has_no_installed_version(self):
        run = lambda cmd, **kw: subprocess.CompletedProcess(cmd, 101, stdout="", stderr="error: no such command: `about`")
        self.assertIsNone(tpl.installed_cargo_about(run=run))

    def test_a_cargo_about_other_than_the_pinned_one_stops_the_regeneration_and_says_how_to_install_it(self):
        with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", self.repo_with_pin(root)):
            with mock.patch.object(tpl, "installed_cargo_about", return_value="1.2.2"):
                with self.assertRaises(SystemExit) as raised:
                    tpl.require_pinned_cargo_about()
        message = str(raised.exception)
        self.assertIn("cargo-about 1.2.2 is installed", message)
        self.assertIn("cargo install cargo-about --locked --version 1.2.3", message)

    def test_a_missing_cargo_about_stops_the_regeneration_and_says_how_to_install_it(self):
        with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", self.repo_with_pin(root)):
            with mock.patch.object(tpl, "installed_cargo_about", return_value=None):
                with self.assertRaises(SystemExit) as raised:
                    tpl.require_pinned_cargo_about()
        message = str(raised.exception)
        self.assertIn("cargo-about is not installed", message)
        self.assertIn("cargo install cargo-about --locked --version 1.2.3", message)

    def test_the_pinned_cargo_about_lets_the_regeneration_go_on(self):
        with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", self.repo_with_pin(root)):
            with mock.patch.object(tpl, "installed_cargo_about", return_value="1.2.3"):
                tpl.require_pinned_cargo_about()

    def test_regenerating_with_another_cargo_about_installs_nothing_and_leaves_the_notice_untouched(self):
        with tempfile.TemporaryDirectory() as root:
            output = Path(root) / "THIRD_PARTY_LICENSES.md"
            output.write_text("as committed\n", encoding="utf-8")
            with (
                mock.patch.object(tpl, "ROOT", self.repo_with_pin(root)),
                mock.patch.object(tpl, "OUTPUT", output),
                mock.patch.object(tpl, "policy_mismatch", return_value=None),
                mock.patch.object(tpl, "installed_cargo_about", return_value="1.2.2"),
                mock.patch.object(tpl, "install_npm") as install_npm,
                mock.patch.object(tpl, "cargo_licenses") as cargo_licenses,
            ):
                with self.assertRaises(SystemExit):
                    tpl.generate(install=True)
            install_npm.assert_not_called()
            cargo_licenses.assert_not_called()
            self.assertEqual(output.read_text(encoding="utf-8"), "as committed\n")

    def test_regenerating_with_the_pinned_cargo_about_writes_the_notice(self):
        with tempfile.TemporaryDirectory() as root:
            output = Path(root) / "THIRD_PARTY_LICENSES.md"
            (Path(root) / "Cargo.lock").write_text("", encoding="utf-8")
            with (
                mock.patch.object(tpl, "ROOT", self.repo_with_pin(root)),
                mock.patch.object(tpl, "OUTPUT", output),
                mock.patch.object(tpl, "policy_mismatch", return_value=None),
                mock.patch.object(tpl, "installed_cargo_about", return_value="1.2.3"),
                mock.patch.object(tpl, "npm_surfaces", return_value=[]),
                mock.patch.object(tpl, "npm_licenses", return_value={}),
                mock.patch.object(tpl, "cargo_licenses", return_value={("MIT", "MIT License", "text"): {("serde", "1.0.0"): ""}}),
                mock.patch.object(tpl, "render", return_value="body\n"),
                mock.patch.object(tpl, "inputs_digest", return_value="digest"),
            ):
                with contextlib.redirect_stdout(io.StringIO()):
                    self.assertEqual(tpl.generate(), 0)
            self.assertEqual(tpl.parse_header(output.read_text(encoding="utf-8"))[2], "body\n")

    def test_moving_the_pin_changes_the_input_hash_so_the_check_asks_for_a_regeneration(self):
        digests = []
        for version in ("1.2.3", "1.2.4"):
            with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", self.repo_with_pin(root, version)):
                for rel in ("about.toml", "deny.toml", "scripts/third-party-licenses.py", *(b[3] for b in tpl.BUNDLED)):
                    target = Path(root) / rel
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_text("same\n", encoding="utf-8")
                digests.append(tpl.inputs_digest("", []))
        self.assertNotEqual(digests[0], digests[1])

    def test_a_change_to_the_install_action_that_keeps_the_version_keeps_the_input_hash(self):
        digests = []
        for sha in ("0000", "1111"):
            with tempfile.TemporaryDirectory() as root, mock.patch.object(tpl, "ROOT", self.repo_with_pin(root)):
                pin = Path(root) / tpl.CARGO_ABOUT_PIN
                pin.write_text(pin.read_text(encoding="utf-8").replace("0000", sha), encoding="utf-8")
                for rel in ("about.toml", "deny.toml", "scripts/third-party-licenses.py", *(b[3] for b in tpl.BUNDLED)):
                    target = Path(root) / rel
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_text("same\n", encoding="utf-8")
                digests.append(tpl.inputs_digest("", []))
        self.assertEqual(digests[0], digests[1])

    def test_no_workflow_or_action_installs_cargo_about_except_the_pinned_install_action(self):
        github = tpl.ROOT / ".github"
        installs = [
            f"{f.relative_to(tpl.ROOT)}: {line.strip()}"
            for f in sorted([*github.rglob("*.yml"), *github.rglob("*.yaml")])
            for line in f.read_text(encoding="utf-8").splitlines()
            if re.search(r"^\s*tool:.*\bcargo-about\b|cargo (?:b?install)\b.*\bcargo-about\b", line)
        ]
        self.assertEqual(installs, [f"{tpl.CARGO_ABOUT_PIN}: tool: cargo-about@{tpl.pinned_cargo_about()}"])

    def test_the_workflow_that_regenerates_the_notice_installs_cargo_about_through_the_pinned_install_action(self):
        workflow = (tpl.ROOT / ".github/workflows/dependabot-licenses.yml").read_text(encoding="utf-8")
        self.assertIn("uses: ./" + str(Path(tpl.CARGO_ABOUT_PIN).parent), workflow)


class ToolingTest(unittest.TestCase):
    def test_type_definitions_and_test_runners_are_tooling(self):
        for name in ("typescript", "vitest", "@types/react", "@playwright/test", "@vitejs/plugin-react"):
            self.assertTrue(tpl.is_tooling(name), name)

    def test_a_package_that_may_be_bundled_is_not_tooling(self):
        for name in ("react", "codemirror", "@codemirror/view", "web-tree-sitter", "@lezer/highlight"):
            self.assertFalse(tpl.is_tooling(name), name)


class HeaderTest(unittest.TestCase):
    def test_header_round_trips_both_hashes_and_the_body(self):
        content = tpl.with_header("body\n", "a" * 64)
        inputs, body_hash, body = tpl.parse_header(content)
        self.assertEqual(inputs, "a" * 64)
        self.assertEqual(body, "body\n")
        self.assertEqual(body_hash, tpl.sha256(b"body\n"))

    def test_file_without_a_header_has_no_hashes(self):
        self.assertEqual(tpl.parse_header("# Third-Party Licenses\n")[:2], (None, None))


class NpmAuthorTest(unittest.TestCase):
    def test_author_string_loses_its_email_and_url(self):
        self.assertEqual(tpl.npm_author({"author": "Rich Harris <r@example.com> (https://x.example)"}), "Rich Harris")

    def test_author_object_uses_its_name(self):
        self.assertEqual(tpl.npm_author({"author": {"name": "Rich Harris"}}), "Rich Harris")


REPO = SCRIPTS_DIR.parent
# The reference pages of the design system serve their own copies of the web
# fonts. They ship in no binary, so the generated notice does not list them;
# NOTICE does, and each family's OFL sits beside its files.
DESIGN_SYSTEM_FONTS = "design-system/fonts/"
# Everything that ships a compiled build of the renderers, and so the Noto
# Sans CJK subset (PDF) and the Bravura outlines (HTML, iReal), with the OFL
# those fonts are under named beside the MIT of the source.
OFL_JSON_MANIFESTS = [
    "packages/npm/package.json",
    "packages/npm-export/package.json",
    "packages/vscode-extension/package.json",
    "crates/napi/package.json",
    *(f"crates/napi/npm/{target}/package.json" for target in (
        "darwin-arm64", "darwin-x64", "linux-arm64-gnu", "linux-x64-gnu", "win32-x64-msvc")),
]


try:
    from fontTools.ttLib import TTFont
except ImportError:
    TTFont = None

# NOTICE calls these two files the publisher's unmodified release
# (adobe-fonts/source-serif, `release` branch, WOFF2/VAR/*.ttf.woff2, version 4.005).
SOURCE_SERIF_SHA256 = {
    "source-serif-4-variable-roman.woff2": "940a76eda1388de39d38c8e7a79bf6ea058a387faee0a9f33c8d25c6ba05e1be",
    "source-serif-4-variable-italic.woff2": "9d28b5749a1ad096a295cb607c521bd1af4cd9979b6f37332daf70143149fb44",
}


class FontCopyrightHolderTest(unittest.TestCase):
    def test_the_holder_is_the_name_without_the_word_the_sign_the_years_or_the_url(self):
        for line, holder in [
            ("(c) 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'.", "Adobe"),
            ("\u00a9 2014 - 2023 Adobe (http://www.adobe.com/), with Reserved Font Name \u2018Source\u2019.", "Adobe"),
            ("Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter)", "The Inter Project Authors"),
            ("Copyright \u00a9 2015, Steinberg Media Technologies GmbH (http://www.steinberg.net/),", "Steinberg Media Technologies GmbH"),
            ("Google Inc.", "Google Inc."),
        ]:
            self.assertEqual(tpl.copyright_holder(line), holder, line)

    def test_a_font_package_license_that_names_the_redistributor_gets_the_holder_the_font_states(self):
        text = "Google Inc.\n\nThis Font Software is licensed under the SIL Open Font License, Version 1.1."
        fixed = tpl.font_package_license(
            text, "(c) 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'."
        )
        self.assertEqual(
            fixed,
            "Copyright 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'."
            "\n\nThis Font Software is licensed under the SIL Open Font License, Version 1.1.",
        )

    def test_a_font_package_license_that_names_the_holder_is_left_alone(self):
        text = "Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter) Inter-Italic.ttf\n\nOFL"
        self.assertEqual(
            tpl.font_package_license(text, "Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter)"),
            text,
        )

    def test_a_year_that_differs_from_the_name_table_does_not_count_as_another_holder(self):
        text = "Copyright \u00a9 2015, Steinberg Media Technologies GmbH (http://www.steinberg.net/),\nwith RFN"
        self.assertEqual(
            tpl.font_package_license(text, "\u00a9 2021, Steinberg Media Technologies GmbH (http://www.steinberg.net/)"),
            text,
        )


@unittest.skipIf(TTFont is None, "needs `pip install fonttools brotli`")
class DesignSystemFontCopyrightTest(unittest.TestCase):
    def test_the_license_beside_every_font_names_the_holder_the_font_file_itself_states(self):
        fonts_dir = REPO / "design-system/fonts"
        checked = 0
        for license_file in sorted(fonts_dir.glob("LICENSE-*.txt")):
            family = license_file.stem.removeprefix("LICENSE-")
            first = license_file.read_text().split("\n", 1)[0]
            for font in sorted(fonts_dir.glob(family + "-*.woff2")):
                stated = tpl.font_file_copyright(font)
                self.assertEqual(
                    tpl.copyright_holder(first), tpl.copyright_holder(stated),
                    f"{license_file.name} says {first!r}, {font.name} says {stated!r}",
                )
                checked += 1
        self.assertGreaterEqual(checked, 8)

    def test_the_noto_sans_jp_package_license_gets_the_holder_its_font_files_state(self):
        directory = REPO / "packages/playground/node_modules/@fontsource-variable/noto-sans-jp"
        if not directory.is_dir():
            self.skipTest("run `npm ci --ignore-scripts` in packages/playground")
        stated = tpl.font_name_copyright(directory)
        fixed = tpl.font_package_license((directory / "LICENSE").read_text(), stated)
        self.assertEqual(tpl.copyright_holder(fixed.split("\n", 1)[0]), "Adobe")


class FontNoticeTest(unittest.TestCase):
    def test_the_only_font_files_in_the_tree_are_the_ones_the_notice_generator_reproduces_the_license_of(self):
        listed = subprocess.run(
            ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
            cwd=REPO, check=True, stdout=subprocess.PIPE, text=True,
        ).stdout.split("\0")
        fonts = {
            p for p in listed
            if p.lower().endswith((".otf", ".ttf", ".woff", ".woff2"))
            and not p.startswith(DESIGN_SYSTEM_FONTS)
        }
        self.assertEqual(
            fonts,
            {
                "crates/render-ireal/assets/ChordSketchChartSerif-Bold.ttf",
                "crates/render-ireal/assets/ChordSketchChartSerif-Italic.ttf",
                "crates/render-ireal/assets/Roboto-Bold.ttf",
                "crates/render-ireal/assets/Roboto-Regular.ttf",
                "crates/render-pdf/assets/NotoSansCJK-subset.otf",
                "crates/render-pdf/assets/NotoSansJP-Accidentals-Bold.otf",
                "crates/render-pdf/assets/NotoSansJP-Accidentals-Regular.otf",
            },
            "a font file was added or removed: update BUNDLED in third-party-licenses.py (with its OFL) and NOTICE",
        )

    def test_every_font_file_in_the_design_system_sits_next_to_the_license_of_its_family(self):
        fonts_dir = REPO / DESIGN_SYSTEM_FONTS
        families = sorted(p.stem.removeprefix("LICENSE-") for p in fonts_dir.glob("LICENSE-*.txt"))
        self.assertTrue(families)
        for font in fonts_dir.glob("*.woff2"):
            self.assertTrue(
                any(font.name.startswith(family + "-") for family in families),
                f"{font.name} has no LICENSE-<family>.txt next to it in {DESIGN_SYSTEM_FONTS}",
            )
        notice = (REPO / "NOTICE").read_text()
        self.assertIn("design-system/fonts/LICENSE-*.txt", notice)

    def test_the_source_serif_files_are_the_publishers_unmodified_release(self):
        for name, digest in SOURCE_SERIF_SHA256.items():
            data = (REPO / DESIGN_SYSTEM_FONTS / name).read_bytes()
            self.assertEqual(hashlib.sha256(data).hexdigest(), digest, name)

    def test_the_notices_credit_noto_sans_jp_and_source_serif_to_adobe_not_to_google(self):
        notice = (REPO / "NOTICE").read_text()
        playground = (REPO / "packages/playground/public/font-licenses.txt").read_text()
        full = (REPO / "THIRD_PARTY_LICENSES.md").read_text()
        self.assertNotIn("Google Inc.\n\nThis Font Software", full)
        self.assertNotIn("Google Inc.", (REPO / DESIGN_SYSTEM_FONTS / "LICENSE-source-serif-4.txt").read_text())
        for text in (notice, playground):
            self.assertIn("Noto Sans JP", text)
            self.assertNotIn("Google Inc.", text)
        self.assertRegex(notice, r"Source Serif 4\s+Copyright 2014 - 2023 Adobe")
        self.assertRegex(playground, r"Noto Sans JP\n\s+Copyright 2014-2021 Adobe")

    def test_the_playground_font_licenses_name_the_holder_of_every_font_the_wasm_export_embeds(self):
        playground = " ".join((REPO / "packages/playground/public/font-licenses.txt").read_text().split())
        for licence in ("crates/render-pdf/assets/OFL.txt", "crates/render-ireal/assets/OFL-SourceSerif4.txt"):
            first = (REPO / licence).read_text().split("\n", 1)[0]
            holder = first.split(" All Rights Reserved.")[0].replace("\u2018", "'").replace("\u2019", "'")
            self.assertIn(holder, playground, licence)

    def test_a_change_to_a_notice_redeploys_the_playground_that_publishes_it(self):
        workflow = (REPO / ".github/workflows/deploy-playground.yml").read_text()
        for path in ("THIRD_PARTY_LICENSES.md", "NOTICE"):
            self.assertIn(f"      - '{path}'\n", workflow)

    def test_the_committed_notice_reproduces_the_license_text_of_every_bundled_font(self):
        notice = (REPO / "THIRD_PARTY_LICENSES.md").read_text()
        for name, _, _, licence in tpl.BUNDLED:
            text = (REPO / licence).read_text().strip()
            self.assertIn(text, notice, name)

    def test_the_notice_names_the_license_file_of_every_bundled_entry(self):
        notice = (REPO / "NOTICE").read_text()
        for name, _, _, licence in tpl.BUNDLED:
            self.assertIn(licence, notice, name)

    def test_the_noto_subset_does_not_claim_a_reserved_font_name_the_upstream_font_does_not_declare(self):
        text = (REPO / "crates/render-pdf/assets/OFL.txt").read_text()
        first = text.split("\n", 1)[0]
        self.assertTrue(first.startswith("Copyright 2014-2021 Adobe"), first)
        self.assertNotIn("Reserved Font Name", first)

    def test_the_crate_that_embeds_the_font_declares_the_ofl_beside_the_mit(self):
        manifest = tomllib.loads((REPO / "crates/render-pdf/Cargo.toml").read_text())
        self.assertEqual(manifest["package"]["license"], "MIT AND OFL-1.1")

    def test_a_package_that_ships_the_compiled_renderers_declares_the_ofl_beside_the_mit(self):
        for path in OFL_JSON_MANIFESTS:
            self.assertEqual(json.loads((REPO / path).read_text())["license"], "MIT AND OFL-1.1", path)
        pyproject = tomllib.loads((REPO / "crates/ffi/pyproject.toml").read_text())
        self.assertEqual(pyproject["project"]["license"], {"text": "MIT AND OFL-1.1"})
        self.assertIn('["MIT", "OFL-1.1"]', (REPO / "packages/ruby/chordsketch.gemspec").read_text())

    def test_a_package_definition_that_installs_a_binary_installs_the_notices_with_it(self):
        for path in ("packaging/aur/chordsketch-bin/PKGBUILD.template", "packaging/aur/chordsketch/PKGBUILD.template",
                     "packaging/homebrew/chordsketch.rb.template", "packaging/homebrew/chordsketch-desktop-formula.rb.template",
                     "packaging/snap/snapcraft.yaml.template", "packaging/macports/Portfile"):
            text = (REPO / path).read_text()
            self.assertIn("NOTICE", text, path)
            self.assertIn("THIRD_PARTY_LICENSES.md", text, path)

    def test_the_macports_portfile_declares_the_ofl_beside_the_mit(self):
        self.assertRegex((REPO / "packaging/macports/Portfile").read_text(), r"(?m)^license\s+MIT OFL-1\.1$")

    def test_the_chocolatey_nuspec_names_a_license_url_because_choco_pack_rejects_the_license_element(self):
        nuspec = (REPO / "packaging/chocolatey/chordsketch.nuspec.template").read_text()
        self.assertIn("<licenseUrl>", nuspec)
        self.assertNotIn("<license ", nuspec)


class PolicyTest(unittest.TestCase):
    def test_about_toml_accepts_exactly_what_deny_toml_allows(self):
        self.assertIsNone(tpl.policy_mismatch())


if __name__ == "__main__":
    unittest.main()
