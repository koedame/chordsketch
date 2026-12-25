#!/usr/bin/env python3
"""Tests for `check-runs-on.py`."""
from __future__ import annotations

import contextlib
import importlib.util
import io
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

SCRIPTS_DIR = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("check_runs_on", SCRIPTS_DIR / "check-runs-on.py")
assert _spec is not None and _spec.loader is not None
check_runs_on = importlib.util.module_from_spec(_spec)
sys.modules["check_runs_on"] = check_runs_on
_spec.loader.exec_module(check_runs_on)


def _reasons(source: str) -> list[str]:
    return [reason for _, reason, _ in check_runs_on.find_violations(source)]


class FindViolationsTest(unittest.TestCase):
    def test_runs_on_is_a_literal_label_then_nothing_is_reported(self) -> None:
        self.assertEqual(_reasons("jobs:\n  a:\n    runs-on: ubuntu-24.04\n"), [])

    def test_runs_on_reads_a_matrix_value_then_nothing_is_reported(self) -> None:
        src = "    runs-on: ${{ matrix.runner || matrix.os }}\n"
        self.assertEqual(_reasons(src), [])

    def test_runs_on_reads_a_repository_variable_then_it_is_reported(self) -> None:
        src = "    runs-on: ${{ vars.LINUX_RUNNER || 'ubuntu-24.04' }}\n"
        self.assertEqual(len(_reasons(src)), 1)

    def test_matrix_runner_reads_a_repository_variable_then_it_is_reported(self) -> None:
        src = "        include:\n          - os: x\n            runner: ${{ vars.R || 'a' }}\n"
        self.assertEqual(len(_reasons(src)), 1)

    def test_matrix_os_list_item_reads_a_repository_variable_then_it_is_reported(self) -> None:
        src = "      matrix:\n        os: [a, '${{ vars.R }}']\n"
        self.assertEqual(len(_reasons(src)), 1)

    def test_block_runs_on_has_a_variable_item_then_it_is_reported(self) -> None:
        src = "    runs-on:\n      - ubuntu-24.04\n      - ${{ vars.EXTRA }}\n    steps:\n      - run: echo ${{ vars.OK }}\n"
        self.assertEqual(len(_reasons(src)), 1)

    def test_runs_on_is_a_self_hosted_label_then_it_is_reported(self) -> None:
        self.assertEqual(len(_reasons("    runs-on: [self-hosted, linux]\n")), 1)

    def test_self_hosted_is_in_a_matrix_value_then_it_is_reported(self) -> None:
        self.assertEqual(len(_reasons("        os: [self-hosted]\n")), 1)

    def test_a_step_reads_a_variable_outside_runs_on_then_nothing_is_reported(self) -> None:
        src = "    runs-on: ubuntu-24.04\n    steps:\n      - run: echo ${{ vars.X }}\n"
        self.assertEqual(_reasons(src), [])

    def test_a_comment_mentions_self_hosted_then_nothing_is_reported(self) -> None:
        src = "    # no self-hosted runners; vars.X is not read\n    runs-on: ubuntu-24.04 # not self-hosted\n"
        self.assertEqual(_reasons(src), [])


class FindLabelViolationsTest(unittest.TestCase):
    def _labels(self, source: str, name: str = "a.yml") -> list[str]:
        return [reason for _, reason, _ in check_runs_on.find_label_violations(source, name)]

    def test_runs_on_is_an_allowed_label_then_nothing_is_reported(self) -> None:
        for label in ("ubuntu-24.04", "ubuntu-24.04-arm", "macos-latest", "macos-15-intel", "windows-latest"):
            self.assertEqual(self._labels(f"    runs-on: {label}\n"), [], label)

    def test_runs_on_reads_the_runner_input_with_an_allowed_fallback_then_nothing_is_reported(self) -> None:
        self.assertEqual(self._labels("    runs-on: ${{ inputs.runner || 'macos-latest' }}\n"), [])

    def test_runs_on_reads_the_runner_input_with_a_fallback_that_is_not_allowed_then_it_is_reported(self) -> None:
        self.assertEqual(len(self._labels("    runs-on: ${{ inputs.runner || 'self-hosted' }}\n")), 1)

    def test_a_runner_is_chosen_by_event_between_allowed_labels_then_nothing_is_reported(self) -> None:
        self.assertEqual(self._labels("            runner: ${{ github.event_name == 'push' && 'macos-latest' || 'macos-15-intel' }}\n"), [])

    def test_a_runner_is_chosen_by_event_and_a_label_is_not_allowed_then_it_is_reported(self) -> None:
        for a, b in (("self-hosted", "macos-latest"), ("macos-latest", "macos-14")):
            src = f"            runner: ${{{{ github.event_name == 'push' && '{a}' || '{b}' }}}}\n"
            self.assertEqual(len(self._labels(src)), 1, src)

    def test_a_runner_is_chosen_by_tag_or_dispatch_between_allowed_labels_then_nothing_is_reported(self) -> None:
        src = "            runner: ${{ (github.ref_type == 'tag' || github.event_name == 'workflow_dispatch') && 'macos-latest' || 'macos-15-intel' }}\n"
        self.assertEqual(self._labels(src), [])

    def test_a_runner_is_chosen_by_tag_or_dispatch_and_a_label_is_not_allowed_then_it_is_reported(self) -> None:
        for a, b in (("self-hosted", "macos-15-intel"), ("macos-latest", "macos-14")):
            src = f"            runner: ${{{{ (github.ref_type == 'tag' || github.event_name == 'workflow_dispatch') && '{a}' || '{b}' }}}}\n"
            self.assertEqual(len(self._labels(src)), 1, src)

    def test_a_runner_is_chosen_by_a_condition_that_is_not_tag_or_dispatch_then_it_is_reported(self) -> None:
        src = "            runner: ${{ (github.ref_type == 'tag' || vars.X == '1') && 'macos-latest' || 'macos-15-intel' }}\n"
        self.assertEqual(len(self._labels(src)), 1)

    def test_a_caller_passes_a_runner_that_is_not_allowed_then_it_is_reported(self) -> None:
        self.assertEqual(len(self._labels("    with:\n      runner: macos-14\n")), 1)

    def test_a_caller_passes_the_intel_runner_then_nothing_is_reported(self) -> None:
        self.assertEqual(self._labels("    with:\n      runner: macos-15-intel\n"), [])

    def test_runs_on_is_the_floating_linux_alias_then_it_is_reported(self) -> None:
        self.assertEqual(len(self._labels("    runs-on: ubuntu-latest\n")), 1)

    def test_runs_on_is_an_older_linux_image_then_it_is_reported(self) -> None:
        self.assertEqual(len(self._labels("    runs-on: ubuntu-22.04\n")), 1)

    def test_an_older_linux_image_in_a_desktop_matrix_runner_then_nothing_is_reported(self) -> None:
        src = "          - runner: ubuntu-22.04\n"
        self.assertEqual(self._labels(src, "desktop-build.yml"), [])
        self.assertEqual(len(self._labels(src, "ffi.yml")), 1)

    def test_the_exception_is_for_the_runner_key_only_then_an_os_cell_is_reported(self) -> None:
        self.assertEqual(len(self._labels("        os: [ubuntu-22.04]\n", "desktop-build.yml")), 1)

    def test_a_matrix_expression_is_the_runner_then_nothing_is_reported(self) -> None:
        for expr in ("${{ matrix.os }}", "${{ matrix.runner || matrix.os }}", "${{ matrix.platform.runner }}"):
            self.assertEqual(self._labels(f"    runs-on: {expr}\n"), [], expr)

    def test_a_flow_list_holds_a_label_that_is_not_allowed_then_only_that_one_is_reported(self) -> None:
        self.assertEqual(len(self._labels("        os: [ubuntu-24.04, macos-13, windows-latest]\n")), 1)

    def test_a_block_runs_on_holds_a_label_that_is_not_allowed_then_it_is_reported(self) -> None:
        self.assertEqual(len(self._labels("    runs-on:\n      - ubuntu-24.04\n      - macos-12\n    steps:\n      - run: x\n")), 1)

    def test_a_comment_mentions_another_label_then_nothing_is_reported(self) -> None:
        self.assertEqual(self._labels("    runs-on: ubuntu-24.04 # not ubuntu-latest\n"), [])


class FindConcurrencyViolationsTest(unittest.TestCase):
    PR_SCOPED = (
        "concurrency:\n"
        "  group: x-${{ github.event.pull_request.number || github.ref }}\n"
        "  cancel-in-progress: ${{ github.event_name == 'pull_request' }}\n"
    )

    def _reasons(self, source: str) -> list[str]:
        return [r for _, r, _ in check_runs_on.find_concurrency_violations(source)]

    def test_a_workflow_without_macos_has_no_concurrency_then_nothing_is_reported(self) -> None:
        self.assertEqual(self._reasons("jobs:\n  a:\n    runs-on: ubuntu-24.04\n"), [])

    def test_a_macos_workflow_has_the_pr_scoped_shape_then_nothing_is_reported(self) -> None:
        self.assertEqual(self._reasons(self.PR_SCOPED + "jobs:\n  a:\n    runs-on: macos-latest\n"), [])

    def test_a_macos_workflow_also_cancels_a_requeued_merge_group_then_nothing_is_reported(self) -> None:
        src = (
            "concurrency:\n  group: x-${{ github.event.pull_request.number || github.ref }}\n"
            "  cancel-in-progress: ${{ github.event_name == 'pull_request' || github.event_name == 'merge_group' }}\n"
            "jobs:\n  a:\n    runs-on: macos-latest\n"
        )
        self.assertEqual(self._reasons(src), [])

    def test_a_macos_workflow_cancels_every_event_but_the_queue_one_then_it_is_reported(self) -> None:
        src = (
            "concurrency:\n  group: x-${{ github.event.pull_request.number || github.ref }}\n"
            "  cancel-in-progress: ${{ github.event_name != 'push' }}\n"
            "jobs:\n  a:\n    runs-on: macos-latest\n"
        )
        self.assertEqual(len(self._reasons(src)), 1)

    def test_a_macos_workflow_never_cancels_then_nothing_is_reported(self) -> None:
        src = "concurrency:\n  group: release-${{ inputs.tag || github.ref }}\n  cancel-in-progress: false\njobs:\n  a:\n    runs-on: macos-latest\n"
        self.assertEqual(self._reasons(src), [])

    def test_a_macos_workflow_has_no_concurrency_then_it_is_reported(self) -> None:
        self.assertEqual(len(self._reasons("jobs:\n  a:\n    runs-on: macos-latest\n")), 1)

    def test_a_macos_matrix_cell_has_no_concurrency_then_it_is_reported(self) -> None:
        self.assertEqual(len(self._reasons("jobs:\n  a:\n    strategy:\n      matrix:\n        os: [ubuntu-24.04, macos-latest]\n")), 1)

    def test_a_macos_workflow_keys_its_group_by_ref_only_then_it_is_reported(self) -> None:
        src = "concurrency:\n  group: x-${{ github.ref }}\n  cancel-in-progress: true\njobs:\n  a:\n    runs-on: macos-latest\n"
        self.assertEqual(len(self._reasons(src)), 1)

    def test_a_macos_workflow_cancels_main_runs_too_then_it_is_reported(self) -> None:
        src = "concurrency:\n  group: x-${{ github.event.pull_request.number || github.ref }}\n  cancel-in-progress: true\njobs:\n  a:\n    runs-on: macos-latest\n"
        self.assertEqual(len(self._reasons(src)), 1)

    def test_a_comment_mentions_macos_then_nothing_is_reported(self) -> None:
        self.assertEqual(self._reasons("# macos-latest is not used here\njobs:\n  a:\n    runs-on: ubuntu-24.04\n"), [])


class MainTest(unittest.TestCase):
    def _run(self, files: dict[str, str]) -> tuple[int, str]:
        with TemporaryDirectory() as tmp:
            for name, text in files.items():
                (Path(tmp) / name).write_text(text, encoding="utf-8")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = check_runs_on.main(["check-runs-on.py", tmp])
            return code, out.getvalue() + err.getvalue()

    def test_every_workflow_is_pinned_then_it_exits_zero(self) -> None:
        code, _ = self._run({"a.yml": "    runs-on: ubuntu-24.04\n"})
        self.assertEqual(code, 0)

    def test_one_workflow_reads_a_variable_then_it_exits_one_and_names_the_file(self) -> None:
        code, out = self._run(
            {"a.yml": "    runs-on: ubuntu-24.04\n", "b.yml": "    runs-on: ${{ vars.R }}\n"}
        )
        self.assertEqual(code, 1)
        self.assertIn("b.yml:1", out)

    def test_one_workflow_names_a_floating_linux_alias_then_it_exits_one(self) -> None:
        code, out = self._run({"a.yml": "    runs-on: ubuntu-latest\n"})
        self.assertEqual(code, 1)
        self.assertIn("a.yml:1", out)

    def test_there_are_no_workflow_files_then_it_exits_one(self) -> None:
        code, _ = self._run({})
        self.assertEqual(code, 1)


class LiveTreeTest(unittest.TestCase):
    def test_the_repository_workflows_are_pinned_then_it_exits_zero(self) -> None:
        root = SCRIPTS_DIR.parent / ".github" / "workflows"
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
            code = check_runs_on.main(["check-runs-on.py", str(root)])
        self.assertEqual(code, 0, out.getvalue())


if __name__ == "__main__":
    unittest.main()
