#!/usr/bin/env python3
"""Tests for `summarize-claude-run.py` and the way `claude.yml` uses it.

The record of what Claude ran is uploaded from a public repository, so the
tests check what must never reach it (tool output, credentials) as well as
what must (the commands and whether each went through).
"""
from __future__ import annotations

import importlib.util
import json
import re
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPT = REPO_ROOT / "scripts" / "summarize-claude-run.py"
CLAUDE_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "claude.yml"

SPEC = importlib.util.spec_from_file_location("summarize_claude_run", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)

GITHUB_TOKEN = "ghp_" + "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8"
FINE_GRAINED_TOKEN = "github_pat_" + "11ABCDEFG0abcdefghij_klmnopqrstuvwxyz0123456789ABCDEFGHIJ"
API_KEY = "sk-ant-oat01-" + "abcdEFGH1234ijklMNOP5678"


def tool_use(identifier: str, name: str, **tool_input: object) -> dict:
    return {
        "type": "assistant",
        "message": {"content": [{"type": "tool_use", "id": identifier, "name": name, "input": tool_input}]},
    }


def tool_result(identifier: str, text: str, is_error: bool = False) -> dict:
    return {
        "type": "user",
        "message": {
            "content": [{"type": "tool_result", "tool_use_id": identifier, "content": text, "is_error": is_error}]
        },
    }


def summarize(messages: list[dict]) -> str:
    return "\n".join(MODULE.summarize(messages))


class SummarizeTests(unittest.TestCase):
    def test_a_bash_call_that_went_through_is_listed_with_its_command(self) -> None:
        text = summarize([tool_use("t1", "Bash", command="git diff origin/main...HEAD"), tool_result("t1", "diff")])
        self.assertIn("0001 Bash [ok]: git diff origin/main...HEAD", text)

    def test_a_call_in_the_permission_denials_is_listed_as_denied(self) -> None:
        text = summarize(
            [
                tool_use("t1", "Bash", command="cargo test"),
                tool_result("t1", "requires approval", is_error=True),
                {"type": "result", "subtype": "success", "num_turns": 2,
                 "permission_denials": [{"tool_name": "Bash", "tool_use_id": "t1", "tool_input": {}}]},
            ]
        )
        self.assertIn("0001 Bash [denied]: cargo test", text)
        self.assertIn("1 permission denials", text)

    def test_a_failed_call_is_listed_as_an_error(self) -> None:
        text = summarize([tool_use("t1", "Bash", command="false"), tool_result("t1", "boom", is_error=True)])
        self.assertIn("0001 Bash [error]: false", text)

    def test_a_call_without_a_result_is_listed_as_having_none(self) -> None:
        self.assertIn("[no-result]", summarize([tool_use("t1", "Read", file_path="README.md")]))

    def test_a_file_tool_is_listed_with_its_path_and_not_its_content(self) -> None:
        text = summarize([tool_use("t1", "Write", file_path="docs/a.md", content="the body of the file")])
        self.assertIn("Write [no-result]: docs/a.md", text)
        self.assertNotIn("the body of the file", text)

    def test_tool_output_is_never_copied_into_the_record(self) -> None:
        text = summarize(
            [tool_use("t1", "Bash", command="ls"), tool_result("t1", f"remote: {GITHUB_TOKEN} was printed")]
        )
        self.assertNotIn(GITHUB_TOKEN, text)
        self.assertNotIn("was printed", text)

    def test_a_credential_in_a_command_is_replaced(self) -> None:
        commands = [
            f"curl -H 'Authorization: Bearer {GITHUB_TOKEN}' https://example.com",
            f"git clone https://user:{GITHUB_TOKEN}@github.com/o/r.git",
            f"echo {FINE_GRAINED_TOKEN}",
            f"ANTHROPIC_API_KEY={API_KEY} run",
            "git -c http.extraheader='AUTHORIZATION: basic eC1hY2Nlc3MtdG9rZW46c2VjcmV0c2VjcmV0c2VjcmV0' fetch",
            "echo " + "Zm9vYmFyYmF6cXV4Zm9vYmFyYmF6cXV4Zm9vYmFyYmF6cXV4MTIz",
        ]
        for command in commands:
            with self.subTest(command=command):
                text = summarize([tool_use("t1", "Bash", command=command), tool_result("t1", "")])
                for secret in (GITHUB_TOKEN, FINE_GRAINED_TOKEN, API_KEY, "eC1hY2Nlc3Mt", "Zm9vYmFyYmF6"):
                    self.assertNotIn(secret, text)
                self.assertIn(MODULE.REDACTED, text)

    def test_a_commit_hash_and_an_ordinary_path_are_kept(self) -> None:
        sha = "0123456789abcdef0123456789abcdef01234567"
        path = "crates/render-text/src/lib.rs"
        text = summarize([tool_use("t1", "Bash", command=f"git show {sha} -- {path}"), tool_result("t1", "")])
        self.assertIn(f"git show {sha} -- {path}", text)

    def test_a_variable_whose_name_only_contains_pat_is_kept(self) -> None:
        for command in ("PATH=/usr/bin cargo test", "cargo install --path=crates/cli", "PATTERN=foo git diff"):
            with self.subTest(command=command):
                text = summarize([tool_use("t1", "Bash", command=command), tool_result("t1", "")])
                self.assertIn(command, text)

    def test_the_value_of_a_variable_named_as_a_personal_access_token_is_replaced(self) -> None:
        for name in ("PAT", "GH_PAT", "CLAUDE_PAT", "PAT_2"):
            with self.subTest(name=name):
                text = summarize([tool_use("t1", "Bash", command=f"{name}=short-value run"), tool_result("t1", "")])
                self.assertIn(f"{name}={MODULE.REDACTED} run", text)

    def test_a_long_command_is_cut_and_a_multiline_command_is_one_line(self) -> None:
        text = summarize([tool_use("t1", "Bash", command="echo a\n" + "x" * 1000), tool_result("t1", "")])
        line = next(line for line in text.splitlines() if line.startswith("0001"))
        self.assertIn("echo a\\n", line)
        self.assertIn("chars)", line)
        self.assertLess(len(line), 400)

    def test_the_record_ends_with_the_number_of_calls(self) -> None:
        text = summarize([tool_use("t1", "Read", file_path="a"), tool_use("t2", "Read", file_path="b")])
        self.assertIn("total: 2 tool calls", text)


class CommandLineTests(unittest.TestCase):
    def run_script(self, source: Path, destination: Path) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(SCRIPT), str(source), str(destination)], capture_output=True, text=True, check=False
        )

    def test_an_execution_file_is_turned_into_a_record(self) -> None:
        with TemporaryDirectory() as tmp:
            source, destination = Path(tmp, "in.json"), Path(tmp, "out.txt")
            source.write_text(json.dumps([tool_use("t1", "Bash", command="git status"), tool_result("t1", "")]))
            result = self.run_script(source, destination)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("0001 Bash [ok]: git status", destination.read_text())

    def test_a_missing_execution_file_gives_a_note_and_does_not_fail(self) -> None:
        with TemporaryDirectory() as tmp:
            destination = Path(tmp, "out.txt")
            result = self.run_script(Path(tmp, "missing.json"), destination)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("no record", destination.read_text())

    def test_a_file_that_is_not_json_gives_a_note_and_does_not_fail(self) -> None:
        with TemporaryDirectory() as tmp:
            source, destination = Path(tmp, "in.json"), Path(tmp, "out.txt")
            source.write_text("not json at all")
            result = self.run_script(source, destination)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("no record", destination.read_text())

    def test_an_output_path_that_cannot_be_written_does_not_fail(self) -> None:
        with TemporaryDirectory() as tmp:
            source = Path(tmp, "in.json")
            source.write_text("[]")
            result = self.run_script(source, Path(tmp, "no-such-directory", "out.txt"))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("could not write the record", result.stderr)


class WorkflowTests(unittest.TestCase):
    def setUp(self) -> None:
        self.text = CLAUDE_WORKFLOW.read_text(encoding="utf-8")

    def allowed_tools(self) -> list[str]:
        match = re.search(r'--allowedTools "([^"]+)"', self.text)
        self.assertIsNotNone(match, "claude.yml has no --allowedTools list")
        assert match is not None
        return match.group(1).split(",")

    def test_bash_is_never_allowed_without_a_command_pattern(self) -> None:
        for rule in self.allowed_tools():
            with self.subTest(rule=rule):
                self.assertNotEqual(rule.strip(), "Bash")
                if rule.startswith("Bash"):
                    self.assertRegex(rule, r"^Bash\([a-z][a-z0-9 -]*:\*\)$")

    def test_no_rule_lets_claude_read_the_job_environment_or_reach_the_network(self) -> None:
        commands = {rule[5:-4].split()[0] for rule in self.allowed_tools() if rule.startswith("Bash(")}
        self.assertFalse(commands & {"env", "printenv", "curl", "wget", "sh", "bash", "ssh", "nc", "openssl"})

    def test_gh_is_limited_to_reading_and_to_editing_a_pull_request(self) -> None:
        for rule in self.allowed_tools():
            if rule.startswith("Bash(gh") and rule != "Bash(gh pr edit:*)":
                with self.subTest(rule=rule):
                    self.assertRegex(rule, r"^Bash\(gh (pr|issue|run) (diff|view|checks|list):\*\)$")

    def test_the_review_can_record_deferred_items_in_the_pull_request_body(self) -> None:
        # claude-review.yml asks for them under a "Deferred" heading there.
        self.assertIn("Bash(gh pr edit:*)", self.allowed_tools())

    def test_git_is_allowed_only_by_subcommand_and_never_for_config_or_remote(self) -> None:
        for rule in self.allowed_tools():
            if rule.startswith("Bash(git"):
                with self.subTest(rule=rule):
                    self.assertRegex(rule, r"^Bash\(git [a-z-]+:\*\)$")
                    self.assertNotRegex(rule, r"git (config|remote|credential|var)")

    def steps(self) -> list[str]:
        body = self.text[self.text.index("    steps:\n") :]
        return re.split(r"(?m)^(?=      - )", body)[1:]

    def step(self, needle: str) -> tuple[int, str]:
        for index, text in enumerate(self.steps()):
            if needle in text:
                return index, text
        self.fail(f"claude.yml has no step containing {needle!r}")

    def test_the_recorder_is_copied_before_claude_runs_and_the_record_is_kept_after(self) -> None:
        copy, _ = self.step('cp scripts/summarize-claude-run.py "$RUNNER_TEMP/summarize-claude-run.py"')
        action, _ = self.step("anthropics/claude-code-action@")
        record, _ = self.step('python3 "$RUNNER_TEMP/summarize-claude-run.py"')
        upload, _ = self.step("actions/upload-artifact@")
        self.assertLess(copy, action)
        self.assertLess(action, record)
        self.assertLess(record, upload)

    def test_the_record_is_written_and_uploaded_even_when_the_action_fails(self) -> None:
        for needle in ('python3 "$RUNNER_TEMP/summarize-claude-run.py"', "actions/upload-artifact@"):
            with self.subTest(step=needle):
                self.assertIn("if: ${{ always()", self.step(needle)[1])

    def test_the_record_steps_are_given_no_secret(self) -> None:
        for needle in ('python3 "$RUNNER_TEMP/summarize-claude-run.py"', "actions/upload-artifact@"):
            with self.subTest(step=needle):
                self.assertNotIn("secrets.", self.step(needle)[1])

    def test_the_upload_is_pinned_to_a_commit_and_the_record_is_kept_for_a_set_time(self) -> None:
        text = self.step("actions/upload-artifact@")[1]
        self.assertRegex(text, r"actions/upload-artifact@[0-9a-f]{40} # v")
        self.assertRegex(text, r"retention-days: \d+")


if __name__ == "__main__":
    unittest.main()
