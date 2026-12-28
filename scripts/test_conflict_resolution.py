#!/usr/bin/env python3
"""Tests that a conflict resolution reaches a pull request only after it compiled.

`resolve-conflicts.yml` runs Claude with a token that cannot push, hands the
rebased commit to a job that compiles it, and pushes it from a third job. The
hand-over script is run against real git repositories; the workflow files are
read for the properties that keep the order.
"""
from __future__ import annotations

import os
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

REPO_ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = REPO_ROOT / ".github" / "workflows"
SCRIPT = REPO_ROOT / ".github" / "scripts" / "conflict_resolution.py"
MARKER = "<!-- auto-resolve-conflicts -->"


def job(workflow: str, name: str) -> str:
    """Return the text of one job of a workflow file."""
    lines = (WORKFLOWS / workflow).read_text(encoding="utf-8").splitlines()
    start = lines.index(f"  {name}:")
    body = []
    for line in lines[start + 1 :]:
        if line.startswith("  ") and not line.startswith("   ") and line.rstrip().endswith(":"):
            break
        body.append(line)
    return "\n".join(body)


class Repository:
    """A repository where `feature` and `main` changed the same lines."""

    def __init__(self, root: Path) -> None:
        self.root = root
        self.env = {
            **os.environ,
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_AUTHOR_NAME": "a",
            "GIT_AUTHOR_EMAIL": "a@example.com",
            "GIT_COMMITTER_NAME": "a",
            "GIT_COMMITTER_EMAIL": "a@example.com",
        }
        self.git("init", "-q", "-b", "main")
        self.commit({"crates/a/src/lib.rs": "base\n", "packages/a/index.ts": "base\n"})
        self.git("switch", "-q", "-c", "feature")

    def git(self, *args: str) -> str:
        return subprocess.run(
            ["git", *args], cwd=self.root, env=self.env, capture_output=True, text=True, check=True
        ).stdout.strip()

    def commit(self, files: dict[str, str]) -> str:
        for name, content in files.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "change")
        return self.git("rev-parse", "HEAD")

    def diverge(self, path: str) -> str:
        """Change `path` on both branches, leaving `feature` checked out; return its head."""
        original = self.commit({path: "feature\n"})
        self.git("switch", "-q", "main")
        self.commit({path: "main\n"})
        self.git("update-ref", "refs/remotes/origin/main", "main")
        self.git("switch", "-q", "feature")
        return original

    def resolve(self, files: dict[str, str]) -> str:
        """Commit a resolution on top of main, as a finished rebase leaves it."""
        self.git("reset", "-q", "--hard", "main")
        return self.commit(files)

    def script(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT), *args], cwd=self.root, env=self.env, capture_output=True, text=True
        )


class HandOverTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        work = Path(self.tmp.name) / "work"
        work.mkdir()
        self.repo = Repository(work)
        self.bundle = str(Path(self.tmp.name) / "resolution.bundle")

    def test_rebase_is_finished_then_the_commit_is_bundled(self) -> None:
        original = self.repo.diverge("crates/a/src/lib.rs")
        resolved = self.repo.resolve({"crates/a/src/lib.rs": "both\n"})
        self.assertEqual(self.repo.script("export", original, self.bundle).stdout.strip(), "resolved")
        self.assertIn(resolved, self.repo.git("bundle", "list-heads", self.bundle))

    def test_nothing_was_committed_then_no_bundle_is_written(self) -> None:
        original = self.repo.diverge("crates/a/src/lib.rs")
        self.assertEqual(self.repo.script("export", original, self.bundle).stdout.strip(), "unchanged")
        self.assertFalse(Path(self.bundle).exists())

    def test_rebase_stopped_at_a_conflict_then_no_bundle_is_written(self) -> None:
        original = self.repo.diverge("crates/a/src/lib.rs")
        with self.assertRaises(subprocess.CalledProcessError):
            self.repo.git("rebase", "main")
        self.assertEqual(self.repo.script("export", original, self.bundle).stdout.strip(), "unfinished")
        self.assertFalse(Path(self.bundle).exists())

    def test_resolution_edits_rust_and_markdown_then_it_may_be_published(self) -> None:
        original = self.repo.diverge("crates/a/src/lib.rs")
        resolved = self.repo.resolve({"crates/a/src/lib.rs": "both\n", "CHANGELOG.md": "both\n"})
        result = self.repo.script("check", original, resolved, "main")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_conflict_is_in_a_file_cargo_does_not_read_then_it_is_refused(self) -> None:
        original = self.repo.diverge("packages/a/index.ts")
        resolved = self.repo.resolve({"packages/a/index.ts": "both\n"})
        result = self.repo.script("check", original, resolved, "main")
        self.assertEqual(result.returncode, 1)
        self.assertIn("packages/a/index.ts", result.stdout)

    def test_resolution_is_not_rebased_onto_the_newer_main_then_it_is_refused(self) -> None:
        original = self.repo.diverge("crates/a/src/lib.rs")
        resolved = self.repo.commit({"crates/a/src/lib.rs": "edited without rebasing\n"})
        result = self.repo.script("check", original, resolved, "main")
        self.assertEqual(result.returncode, 1)
        self.assertIn("not rebased", result.stdout)


class WorkflowOrderTest(unittest.TestCase):
    def test_claude_runs_then_its_job_cannot_write_contents_or_use_the_pat(self) -> None:
        resolve = job("resolve-conflicts.yml", "resolve")
        self.assertIn("contents: read", resolve)
        self.assertNotIn("contents: write", resolve)
        self.assertNotIn("secrets.CLAUDE_PAT", resolve)
        self.assertIn('--disallowedTools "Bash(git push:*)"', resolve)

    def test_branch_code_is_compiled_then_that_job_holds_no_secret(self) -> None:
        verify = job("resolve-conflicts.yml", "verify")
        self.assertIn("cargo check --workspace", verify)
        self.assertNotIn("secrets.", verify)
        self.assertNotIn(": write", verify)

    def test_resolution_is_misformatted_then_the_job_that_gates_the_push_fails(self) -> None:
        verify = job("resolve-conflicts.yml", "verify")
        self.assertIn("components: rustfmt", verify)
        self.assertIn("run: cargo fmt --all --check", verify)

    def test_compile_check_did_not_pass_then_nothing_is_pushed(self) -> None:
        publish = job("resolve-conflicts.yml", "publish")
        push = publish[publish.index("- name: Push the compiled commit") : publish.index("- name: Report")]
        self.assertIn("needs: [resolve, verify]", publish)
        self.assertIn("if: needs.verify.result == 'success'", push)
        self.assertEqual((WORKFLOWS / "resolve-conflicts.yml").read_text(encoding="utf-8").count("git push --force"), 1)

    def test_request_is_posted_then_only_resolve_conflicts_answers_it(self) -> None:
        request = (WORKFLOWS / "auto-resolve-conflicts.yml").read_text(encoding="utf-8")
        self.assertIn(f"'{MARKER}'", request)
        self.assertIn("**Do not push.**", request)
        self.assertNotIn("git push", request)
        self.assertIn(f"!contains(github.event.comment.body, '{MARKER}')", job("claude.yml", "claude"))
        self.assertIn(f"contains(github.event.comment.body, '{MARKER}')", job("resolve-conflicts.yml", "resolve"))


if __name__ == "__main__":
    unittest.main()
