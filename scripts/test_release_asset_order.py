#!/usr/bin/env python3
"""A published Release's assets are never added to or replaced.

A release workflow creates its Release as a draft, fills it, and publishes
it. Whatever writes an asset therefore has to be finished before the job
that publishes. A job that merely does not `needs:` the publishing job is not
enough: it runs alongside it and can land on either side of publication. So
the rule held here is that every job writing an asset is one the publishing
job waits for, directly or indirectly, including through the reusable
workflows and local actions it calls.

A pull request cannot show this by running the workflows: they only run when
a release tag is pushed.

Usage:
    python3 -m unittest scripts/test_release_asset_order.py
"""
from __future__ import annotations

import re
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

PUBLISH = "--draft=false"
ASSET_WRITE = re.compile(
    r"\bgh release (?:upload|create|delete-asset)\b"
    r"|uploads\.github\.com"
    r"|releases/assets/"
    r"|\b(?:upload|update|delete)ReleaseAsset\b"
    r"|uses:\s*(?:softprops/action-gh-release|ncipollo/release-action"
    r"|actions/upload-release-asset|svenstaro/upload-release-action"
    r"|tauri-apps/tauri-action)@"
)
CALLED_WORKFLOW = re.compile(r"^    uses:\s*\./\.github/workflows/([\w.-]+)", re.MULTILINE)
LOCAL_ACTION = re.compile(r"uses:\s*\./\.github/actions/([\w-]+)")
JOB_HEADER = re.compile(r"^  ([\w-]+):\s*(?:#.*)?$")


def code(text: str) -> str:
    """`text` without comment lines, with backslash continuations joined."""
    kept = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
    return re.sub(r"\\\n\s*", "", kept)


def jobs_of(workflow: str) -> dict[str, str]:
    """Return `{job id: job block}`. Stdlib only, like the rest of `scripts/`."""
    jobs: dict[str, list[str]] = {}
    current: list[str] | None = None
    inside = False
    for line in code(workflow).splitlines():
        if line and not line.startswith(" "):
            inside = line.rstrip() == "jobs:"
            current = None
            continue
        if not inside:
            continue
        header = JOB_HEADER.match(line)
        if header:
            current = jobs.setdefault(header.group(1), [])
        elif current is not None:
            current.append(line)
    return {name: "\n".join(lines) for name, lines in jobs.items()}


def needs_of(job: str) -> set[str]:
    match = re.search(r"^    needs:[ \t]*(.*)$((?:\n      -.*)*)", job, re.MULTILINE)
    if match is None:
        return set()
    inline, block = match.group(1).split(" #")[0].strip(), match.group(2)
    if inline.startswith("[") and not inline.endswith("]"):
        raise AssertionError(f"`needs:` spans several lines, which this scanner cannot read: {inline}")
    names = inline.strip("[]").split(",") if inline else re.findall(r"-[ \t]*([\w-]+)", block)
    return {name.strip() for name in names if name.strip()}


def ancestors(jobs: dict[str, str], name: str) -> set[str]:
    seen: set[str] = set()
    pending = list(needs_of(jobs[name]))
    while pending:
        job = pending.pop()
        if job not in seen:
            seen.add(job)
            pending.extend(needs_of(jobs[job]))
    return seen


def violations(root: Path) -> tuple[list[str], set[str]]:
    """Return `(problems, names of the workflows that publish a Release)`."""
    workflows = {
        path.name: jobs_of(path.read_text(encoding="utf-8"))
        for path in sorted((root / ".github" / "workflows").glob("*.y*ml"))
    }
    actions = {
        path.parent.name: code(path.read_text(encoding="utf-8"))
        for path in sorted((root / ".github" / "actions").glob("*/action.y*ml"))
    }

    def writes(job: str) -> bool:
        return (
            bool(ASSET_WRITE.search(job))
            or any(writes(actions[name]) for name in LOCAL_ACTION.findall(job))
            or any(writes(inner) for name in CALLED_WORKFLOW.findall(job) for inner in workflows[name].values())
        )

    problems: list[str] = []
    publishers: set[str] = set()
    covered: set[str] = set()

    def cover(name: str) -> None:
        if name not in covered:
            covered.add(name)
            for job in workflows[name].values():
                for called in CALLED_WORKFLOW.findall(job):
                    cover(called)

    for workflow, jobs in workflows.items():
        publishing = [name for name, job in jobs.items() if PUBLISH in job]
        if not publishing:
            continue
        publishers.add(workflow)
        cover(workflow)
        if len(publishing) != 1:
            problems.append(f"{workflow}: more than one job publishes the Release: {publishing}")
            continue
        publish = publishing[0]
        before = ancestors(jobs, publish)
        for name, job in jobs.items():
            if name != publish and name not in before and writes(job):
                problems.append(f"{workflow}: job `{name}` writes a Release asset and `{publish}` does not wait for it")
            if "gh release create" in job and not re.search(r"--draft(?![=\w-])", job):
                problems.append(f"{workflow}: job `{name}` creates a Release that is not a draft")
        if writes(jobs[publish].split(PUBLISH, 1)[1]):
            problems.append(f"{workflow}: job `{publish}` writes a Release asset after publishing")

    for workflow, jobs in workflows.items():
        if workflow not in covered:
            for name, job in jobs.items():
                if writes(job):
                    problems.append(f"{workflow}: job `{name}` writes a Release asset outside a publishing workflow")
    return problems, publishers


class ReleaseAssetOrderTest(unittest.TestCase):
    def test_both_release_workflows_are_found_to_publish(self) -> None:
        self.assertLessEqual({"release.yml", "desktop-release.yml"}, violations(REPO_ROOT)[1])

    def test_no_job_writes_an_asset_after_the_release_is_published(self) -> None:
        self.assertEqual([], violations(REPO_ROOT)[0])


RELEASE = """\
jobs:
  create:
    runs-on: ubuntu-24.04
    steps:
      - run: gh release create "$TAG" --draft
  publish:
    needs: [create]
    steps:
      - run: gh release edit "$TAG" --draft=false
"""


class ScannerTest(unittest.TestCase):
    def problems(self, release: str, *, action_body: str = "", **workflows: str) -> list[str]:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            directory = root / ".github" / "workflows"
            directory.mkdir(parents=True)
            for name, text in {"release": release, **workflows}.items():
                (directory / f"{name}.yml").write_text(text, encoding="utf-8")
            if action_body:
                action = root / ".github" / "actions" / "add-asset"
                action.mkdir(parents=True)
                (action / "action.yml").write_text(action_body, encoding="utf-8")
            return violations(root)[0]

    def assert_one(self, needle: str, problems: list[str]) -> None:
        self.assertEqual(1, len(problems), problems)
        self.assertIn(needle, problems[0])

    def test_a_draft_that_is_filled_before_publishing_passes(self) -> None:
        self.assertEqual([], self.problems(RELEASE))

    def test_an_upload_in_a_job_after_publishing_fails(self) -> None:
        late = "  late:\n    needs:\n      - publish\n    steps:\n      - run: gh release upload \"$TAG\" a.txt\n"
        self.assert_one("job `late`", self.problems(RELEASE + late))

    def test_an_upload_in_a_job_that_races_publishing_fails(self) -> None:
        race = "  race:\n    needs: create\n    steps:\n      - run: |\n          gh release \\\n            upload \"$TAG\" a.txt\n"
        self.assert_one("job `race`", self.problems(RELEASE + race))

    def test_an_upload_inside_a_called_workflow_fails(self) -> None:
        call = "  channel:\n    needs: [publish]\n    uses: ./.github/workflows/channel.yml\n"
        channel = "jobs:\n  push:\n    steps:\n      - uses: softprops/action-gh-release@v2\n"
        self.assert_one("job `channel`", self.problems(RELEASE + call, channel=channel))

    def test_an_upload_inside_a_local_action_fails(self) -> None:
        late = "  late:\n    needs: [publish]\n    steps:\n      - uses: ./.github/actions/add-asset\n"
        body = "runs:\n  steps:\n    - run: gh release upload \"$TAG\" a.txt\n"
        self.assert_one("job `late`", self.problems(RELEASE + late, action_body=body))

    def test_an_upload_after_publishing_in_the_same_job_fails(self) -> None:
        release = RELEASE + "      - run: gh release upload \"$TAG\" a.txt\n"
        self.assert_one("after publishing", self.problems(release))

    def test_an_upload_from_another_workflow_fails(self) -> None:
        other = "jobs:\n  add:\n    steps:\n      - run: gh release upload \"$TAG\" a.txt\n"
        self.assert_one("other.yml: job `add`", self.problems(RELEASE, other=other))

    def test_a_release_created_already_published_fails(self) -> None:
        release = RELEASE.replace('"$TAG" --draft\n', '"$TAG"\n')
        self.assert_one("not a draft", self.problems(release))


if __name__ == "__main__":
    unittest.main()
