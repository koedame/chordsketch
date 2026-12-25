#!/usr/bin/env python3
"""Delete the GitHub Releases older than the one just published.

ChordSketch is pre-1.0, and an old release can carry a vulnerability that
a newcomer would then install, so only the newest release of each tag
family stays on the Releases page. The two families are the
library / CLI (`v<X.Y.Z>`) and the desktop app (`desktop-v<X.Y.Z>`);
they ship independently, so one family's newest release is never
touched by the other's prune.

What is deleted is the release and its assets. The git tag stays: the
registries (crates.io, the Homebrew `desktop` formula, MacPorts, AUR's
source package) resolve source archives through it.

Selection, given the tag that was just published (`--tag`):

* Only tags of the same family are considered; `beta-channel`-style tags
  and the other family's tags are ignored.
* If a *newer* release of the family exists (a re-run for an old tag),
  nothing is deleted.
* A release older than `--tag` is deleted. When `--tag` is itself a
  prerelease (`-rc.1`), only older prereleases go: publishing a
  prerelease never removes the newest stable release.
* A library / CLI release is kept while a package channel serves it or an
  older one. winget and Chocolatey install from the release's zip, and
  both lag the release (a winget-pkgs PR waits for review, a Chocolatey
  version waits for moderation), so deleting the previous release at
  publication would turn `winget install` / `choco install` into a 404
  until the channel catches up. A release newer than the served one is
  kept too: its version may be waiting for review, and the channel starts
  serving it the moment it is approved. The kept releases are deleted by
  a later run, once the channel serves the newest version. If a channel
  cannot be asked, nothing is deleted and the run fails: a deletion
  cannot be undone.

`--latest-of library|desktop` stands in for `--tag` and prunes against the
newest release of that family; the scheduled run uses it so the releases
kept above are deleted once the channels have moved on.

Usage: prune-old-releases.py (--tag v0.10.0 | --latest-of library) [--repo OWNER/REPO] [--dry-run]
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import urllib.error
import urllib.request
from typing import Callable, Optional

TAG_RE = re.compile(
    r"^(?P<family>(?:desktop-)?)v(?P<major>\d+)\.(?P<minor>\d+)\.(?P<patch>\d+)"
    r"(?:-(?P<pre>[0-9A-Za-z.-]+))?$"
)

Runner = Callable[[list[str]], str]
Fetcher = Callable[[str], str]

WINGET_REPO = "microsoft/winget-pkgs"
WINGET_PACKAGE_DIR = "manifests/k/koedame/chordsketch"
CHOCOLATEY_PACKAGE = "chordsketch"
NUGET_UNLISTED_PUBLISHED = "1900-01-01"
LIBRARY_PREFIX = "v"


def parse_tag(tag: str) -> Optional[tuple[str, tuple]]:
    """Return `(family, sort_key)` for a release tag, or None if it is not one."""
    m = TAG_RE.match(tag)
    if m is None:
        return None
    pre = m.group("pre")
    # SemVer precedence: a prerelease sorts below its release; numeric
    # identifiers sort below alphanumeric ones and compare as numbers.
    if pre is None:
        pre_key: tuple = (1,)
    else:
        pre_key = (
            0,
            tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre.split(".")),
        )
    key = (int(m.group("major")), int(m.group("minor")), int(m.group("patch")), pre_key)
    return m.group("family"), key


def is_prerelease(tag: str) -> bool:
    m = TAG_RE.match(tag)
    return m is not None and m.group("pre") is not None


def plan(release_tags: list[str], current: str) -> tuple[list[str], Optional[str]]:
    """Decide what to delete: `(tags_to_delete, reason_for_deleting_nothing)`."""
    parsed_current = parse_tag(current)
    if parsed_current is None:
        raise ValueError(f"not a release tag: {current!r}")
    family, current_key = parsed_current
    if current not in release_tags:
        raise ValueError(f"release {current!r} does not exist; refusing to prune")

    siblings = {
        tag: parsed[1]
        for tag in release_tags
        if (parsed := parse_tag(tag)) is not None and parsed[0] == family and tag != current
    }
    newest = max(siblings, key=siblings.__getitem__, default=None)
    if newest is not None and siblings[newest] > current_key:
        return [], f"{newest} is newer than {current}; {current} is not the newest release"

    stale: list[str] = []
    for tag in siblings:
        if is_prerelease(current) and not is_prerelease(tag):
            continue
        stale.append(tag)
    return sorted(stale, key=siblings.__getitem__), None


class ChannelError(Exception):
    pass


def library_tags(tags: list[str]) -> list[str]:
    found = [
        (parsed[1], tag)
        for tag in tags
        if (parsed := parse_tag(tag)) is not None and parsed[0] == "" and not is_prerelease(tag)
    ]
    return [tag for _, tag in sorted(found, reverse=True)]


def winget_latest(gh: Runner) -> Optional[str]:
    try:
        listing = json.loads(gh(["api", f"repos/{WINGET_REPO}/contents/{WINGET_PACKAGE_DIR}"]))
    except subprocess.CalledProcessError as e:
        if "HTTP 404" in (e.stderr or ""):
            return None
        raise ChannelError(f"could not list winget versions: {e.stderr}") from e
    except json.JSONDecodeError as e:
        raise ChannelError(f"could not read the winget version listing: {e}") from e
    versions = [
        f"{LIBRARY_PREFIX}{entry['name']}"
        for entry in listing
        if isinstance(entry, dict) and entry.get("type") == "dir"
    ]
    newest = library_tags(versions)
    return newest[0] if newest else None


def chocolatey_latest(fetch: Fetcher, candidates: list[str]) -> Optional[str]:
    for tag in candidates:
        version = tag[len(LIBRARY_PREFIX):]
        url = (
            "https://community.chocolatey.org/api/v2/"
            f"Packages(Id='{CHOCOLATEY_PACKAGE}',Version='{version}')"
        )
        try:
            text = fetch(url)
        except urllib.error.HTTPError as e:
            if e.code == 404:
                continue
            raise ChannelError(f"Chocolatey feed error for {version}: HTTP {e.code}") from e
        except OSError as e:
            raise ChannelError(f"Chocolatey feed error for {version}: {e}") from e
        m = re.search(r"<d:Published[^>]*>([^<]*)</d:Published>", text)
        if m is None:
            raise ChannelError(f"Chocolatey feed did not report Published for {version}")
        if not m.group(1).strip().startswith(NUGET_UNLISTED_PUBLISHED):
            return tag
    return None


def still_distributed(
    stale: list[str], current: str, gh: Runner, fetch: Fetcher
) -> dict[str, str]:
    kept: dict[str, str] = {}
    parsed_current = parse_tag(current)
    if not stale or parsed_current is None or parsed_current[0] != "":
        return kept
    served = {"winget": winget_latest(gh)}
    if not is_prerelease(current):
        served["Chocolatey"] = chocolatey_latest(fetch, [current, *library_tags(stale)])
    for channel, tag in served.items():
        for candidate in installable_later(stale, current, tag):
            kept.setdefault(candidate, channel)
    return kept


def installable_later(stale: list[str], current: str, served: Optional[str]) -> list[str]:
    """Return the stale releases a channel serves now or may still start serving."""
    stable = library_tags(stale)
    if served is None:
        return stable
    served_key = parse_tag(served)[1]
    if served_key >= parse_tag(current)[1]:
        return []
    return [tag for tag in stable if parse_tag(tag)[1] >= served_key]


def _gh(args: list[str]) -> str:
    return subprocess.run(
        ["gh", *args], check=True, capture_output=True, text=True
    ).stdout


def _fetch(url: str) -> str:
    request = urllib.request.Request(url, headers={"User-Agent": "chordsketch-prune-old-releases"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return response.read().decode("utf-8", "replace")


def newest_of(release_tags: list[str], family: str) -> Optional[str]:
    wanted = "" if family == "library" else "desktop-"
    found = [
        (parsed[1], tag)
        for tag in release_tags
        if (parsed := parse_tag(tag)) is not None and parsed[0] == wanted
    ]
    return max(found)[1] if found else None


def main(argv: Optional[list[str]] = None, gh: Runner = _gh, fetch: Fetcher = _fetch) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    which = parser.add_mutually_exclusive_group(required=True)
    which.add_argument("--tag", help="the release just published, e.g. v0.10.0")
    which.add_argument(
        "--latest-of",
        choices=["library", "desktop"],
        help="prune against the newest release of this family (for scheduled runs)",
    )
    parser.add_argument("--repo", default="koedame/chordsketch")
    parser.add_argument("--dry-run", action="store_true", help="print the plan, delete nothing")
    args = parser.parse_args(argv)

    listing = json.loads(
        gh(["release", "list", "-R", args.repo, "--limit", "1000", "--json", "tagName"])
    )
    tags = [r["tagName"] for r in listing]
    current = args.tag
    if current is None:
        current = newest_of(tags, args.latest_of)
        if current is None:
            print(f"::error::no release of the {args.latest_of} family; refusing to prune", file=sys.stderr)
            return 1
    try:
        stale, reason = plan(tags, current)
    except ValueError as e:
        print(f"::error::{e}", file=sys.stderr)
        return 1
    if reason:
        print(f"::notice::Nothing deleted: {reason}")
        return 0

    try:
        kept = still_distributed(stale, current, gh, fetch)
    except ChannelError as e:
        print(f"::error::{e}; deleting nothing", file=sys.stderr)
        return 1
    for tag in stale:
        if tag in kept:
            verb = "would keep" if args.dry_run else "keeping"
            print(f"{verb} release {tag}: {kept[tag]} has not moved past it")
    stale = [tag for tag in stale if tag not in kept]
    if not stale:
        print(f"No release older than {current} to delete.")
        return 0

    failed = 0
    for tag in stale:
        if args.dry_run:
            print(f"would delete release {tag} (tag kept)")
            continue
        try:
            # No `--cleanup-tag`: the git tag must survive.
            gh(["release", "delete", tag, "-R", args.repo, "--yes"])
            print(f"deleted release {tag} (tag kept)")
        except subprocess.CalledProcessError as e:
            failed += 1
            print(f"::error::could not delete release {tag}: {e.stderr}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
