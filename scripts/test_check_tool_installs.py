#!/usr/bin/env python3
"""Tests for `check-tool-installs.py`."""
from __future__ import annotations

import contextlib
import importlib.util
import io
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

SCRIPTS_DIR = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "check_tool_installs", SCRIPTS_DIR / "check-tool-installs.py"
)
assert _spec is not None and _spec.loader is not None
check_tool_installs = importlib.util.module_from_spec(_spec)
sys.modules["check_tool_installs"] = check_tool_installs
_spec.loader.exec_module(check_tool_installs)


def _count(source: str) -> int:
    return len(check_tool_installs.find_violations(source))


class CargoInstallTest(unittest.TestCase):
    def test_cargo_install_has_no_version_then_it_is_reported(self) -> None:
        self.assertEqual(_count("        run: cargo install cross --locked\n"), 1)

    def test_cargo_install_names_a_version_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("        run: cargo install cross --version 0.2.5 --locked\n"), 0)

    def test_the_version_is_on_a_continuation_line_then_nothing_is_reported(self) -> None:
        source = "          cargo install tree-sitter-cli \\\n            --locked --version \"$version\"\n"
        self.assertEqual(_count(source), 0)

    def test_cargo_install_builds_a_local_path_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("          cargo install --path crates/cli\n"), 0)

    def test_cargo_install_from_git_without_a_rev_then_it_is_reported(self) -> None:
        self.assertEqual(_count("          cargo install --git https://example.invalid/x x\n"), 1)


class NpmGlobalInstallTest(unittest.TestCase):
    def test_a_scoped_package_has_no_version_then_it_is_reported(self) -> None:
        self.assertEqual(_count("        run: npm install -g @napi-rs/cli\n"), 1)

    def test_a_scoped_package_names_a_version_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("        run: npm install -g @napi-rs/cli@3.11.1\n"), 0)

    def test_an_unscoped_package_names_a_version_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("          npm install -g npm@11.19.1\n"), 0)

    def test_one_of_two_packages_has_no_version_then_it_is_reported(self) -> None:
        self.assertEqual(_count("          npm i --global a@1.0.0 b\n"), 1)

    def test_a_local_install_from_the_lockfile_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("          npm install --no-audit\n"), 0)


class PipInstallTest(unittest.TestCase):
    def test_a_package_has_no_version_then_it_is_reported(self) -> None:
        self.assertEqual(_count("        run: python3 -m pip install pip-audit\n"), 1)

    def test_every_package_names_a_version_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("        run: python3 -m pip install fonttools==4.66.1 brotli==1.2.0\n"), 0)

    def test_it_reads_a_requirements_file_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("        run: python3 -m pip install -r packaging/requirements.txt\n"), 0)

    def test_it_installs_from_a_local_directory_only_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("        run: pip install chordsketch --find-links dist --no-index\n"), 0)


class GemInstallTest(unittest.TestCase):
    def test_gems_have_no_version_then_it_is_reported(self) -> None:
        self.assertEqual(_count("        run: gem install ffi minitest\n"), 1)

    def test_every_gem_names_a_version_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("        run: gem install ffi:1.17.4 minitest:6.1.0\n"), 0)


class ExemptionTest(unittest.TestCase):
    def test_the_line_above_carries_the_marker_then_nothing_is_reported(self) -> None:
        source = (
            "          # unpinned-install: checks the README's install command\n"
            "          cargo install chordsketch --locked\n"
        )
        self.assertEqual(_count(source), 0)

    def test_the_marker_has_no_reason_then_it_is_reported(self) -> None:
        source = "          # unpinned-install:\n          cargo install chordsketch --locked\n"
        self.assertEqual(_count(source), 1)

    def test_the_marker_is_two_lines_above_then_it_is_reported(self) -> None:
        source = (
            "          # unpinned-install: checks the README's install command\n"
            "          mkdir -p x\n"
            "          cargo install chordsketch --locked\n"
        )
        self.assertEqual(_count(source), 1)

    def test_a_step_name_mentions_an_install_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("    name: cargo install chordsketch\n"), 0)

    def test_a_comment_mentions_an_install_then_nothing_is_reported(self) -> None:
        self.assertEqual(_count("      # `npm install -g` is how the CLI is installed\n"), 0)


class MainTest(unittest.TestCase):
    def _run(self, files: dict[str, str]) -> tuple[int, str]:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, text in files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            out = io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
                code = check_tool_installs.main(["check-tool-installs.py", str(root)])
        return code, out.getvalue()

    def test_a_composite_action_installs_an_unversioned_tool_then_it_fails(self) -> None:
        code, out = self._run({
            "workflows/ci.yml": "jobs: {}\n",
            "actions/x/action.yml": "runs:\n  steps:\n    - run: npm install -g foo\n",
        })
        self.assertEqual(code, 1)
        self.assertIn("action.yml:3", out)

    def test_every_install_names_a_version_then_it_passes(self) -> None:
        code, _ = self._run({"workflows/ci.yml": "        run: cargo install x --version 1.0.0\n"})
        self.assertEqual(code, 0)

    def test_there_are_no_workflow_files_then_it_fails(self) -> None:
        code, _ = self._run({})
        self.assertEqual(code, 1)

    def test_the_repository_workflows_name_every_version_then_it_passes(self) -> None:
        root = SCRIPTS_DIR.parent / ".github"
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(check_tool_installs.main(["check-tool-installs.py", str(root)]), 0)


if __name__ == "__main__":
    unittest.main()
