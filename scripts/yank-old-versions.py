#!/usr/bin/env python3
"""Mark every version older than a release as unfit to install, on crates.io and npm.

ChordSketch is pre-1.0, and an old version can carry a vulnerability that a
newcomer would then install, so only the newest version of each package
should be picked by a fresh install. This script yanks (crates.io) or
deprecates (npm) every version of every package of the release that is
older than the release just published.

    python3 scripts/yank-old-versions.py crates --version 0.10.0 [--dry-run]
    python3 scripts/yank-old-versions.py npm    --version 0.10.0 [--dry-run]

Both are reversible: `cargo yank --undo` and `npm deprecate <spec> ""`.
Neither breaks an existing lockfile; a yanked or deprecated version just
stops being chosen for a new install.

Which packages: those `ci/release-channels.toml` versions with the release
tag, the same set `publish-registries.py` publishes, plus the retired crates
in `RETIRED_CRATES`. A retired crate has no release of its own, so every
version of it older than `V` is marked once the registry serves `V` of the
crate that took over its code.

Which versions of a package are marked, given the release version `V`:

* only versions older than `V`; `V` itself and anything newer are never
  touched, so re-running for an old release is harmless
* when `V` is a prerelease (`-rc.1`), only older prereleases; publishing a
  prerelease never marks the newest stable version
* never a version that `V` of another package of the release still
  depends on (its requirement matches that version): marking it would make
  `V` impossible to install
* nothing at all for a package whose `V` the registry does not serve: a
  package whose publish failed keeps the version it has

Credentials: `CARGO_REGISTRY_TOKEN` (crates.io, scope `yank` only) and
`NODE_AUTH_TOKEN` (npm, can deprecate but not publish). A token the
registry rejects stops the run at once with an error that quotes the
registry's own reason and names the secret; versions already marked stay
marked, and a re-run picks up the rest. The reason is not guessed: a token
can be refused for being expired, revoked, short of scope, or (npm) because
the account or package demands two-factor authentication.

Stdlib only. Every problem is printed as a `::error::` annotation.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Callable, Optional

SCRIPTS_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPTS_DIR.parent
sys.path.insert(0, str(SCRIPTS_DIR))

from _release_channels import load_channels  # noqa: E402

USER_AGENT = "chordsketch-yank-old-versions (+https://github.com/koedame/chordsketch)"
HTTP_TIMEOUT = 30
NPM_REGISTRY = "https://registry.npmjs.org"
CRATES_API = "https://crates.io/api/v1/crates"

RETIRED_CRATES = {"chordsketch-convert-musicxml": "chordsketch-convert"}

DEPRECATION_MESSAGE = (
    "ChordSketch is in beta: only the newest version is supported, and older versions may contain "
    "known vulnerabilities. Upgrade to the latest version."
)

# What a registry says when the credential, not the request, is the problem.
AUTH_FAILURE = re.compile(
    r"\b(401|403)\b|unauthori[sz]ed|forbidden|ENEEDAUTH|E401|E403|authentication|invalid token|token .*(expired|revoked)"
    r"|must be logged in|permission denied|does not have (the )?permission",
    re.IGNORECASE,
)

# npm refuses a token that cannot satisfy the package's two-factor setting:
# "Two-factor authentication is required to publish this package but an
# automation token was specified". The token is fine; its settings are not.
TWO_FACTOR = re.compile(r"two-factor authentication|\b2FA\b|\bOTP\b|one-time password", re.IGNORECASE)

REASON_LIMIT = 400

Fetch = Callable[..., tuple[int, str]]
Runner = Callable[[list[str], dict[str, str]], subprocess.CompletedProcess]


# ---------------------------------------------------------------- versions

VERSION_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$")


def parse_version(text: str) -> Optional[tuple]:
    """SemVer precedence key for `text`, or None when it is not a version."""
    m = VERSION_RE.match(text)
    if m is None:
        return None
    pre = m.group(4)
    if pre is None:
        pre_key: tuple = (1,)
    else:
        pre_key = (0, tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre.split(".")))
    return int(m.group(1)), int(m.group(2)), int(m.group(3)), pre_key


def is_prerelease(text: str) -> bool:
    m = VERSION_RE.match(text)
    return m is not None and m.group(4) is not None


def older_versions(versions: list[str], current: str) -> list[str]:
    """The versions to mark: older than `current`, prereleases only for a prerelease."""
    current_key = parse_version(current)
    if current_key is None:
        raise ValueError(f"not a version: {current!r}")
    out = []
    for version in versions:
        key = parse_version(version)
        if key is None or key >= current_key:
            continue
        if is_prerelease(current) and not is_prerelease(version):
            continue
        out.append(version)
    return sorted(out, key=parse_version)  # type: ignore[arg-type]


# ---------------------------------------------------------------- requirements

COMPARATOR_RE = re.compile(r"^(\^|~|=|>=|<=|>|<)?\s*v?(\d+|\*|x|X)(?:\.(\d+|\*|x|X))?(?:\.(\d+|\*|x|X))?(?:-([0-9A-Za-z.-]+))?$")


def _bounds(op: str, major: int, minor: Optional[int], patch: Optional[int]) -> tuple[tuple, Optional[tuple]]:
    """`[lower, upper)` for one comparator; `upper` None means unbounded. Release versions only."""
    low = (major, minor or 0, patch or 0)
    if op == "=":
        if patch is not None:
            return low, (major, minor or 0, patch + 1)
        if minor is not None:
            return low, (major, minor + 1, 0)
        return low, (major + 1, 0, 0)
    if op == "~":
        if minor is None:
            return low, (major + 1, 0, 0)
        return low, (major, minor + 1, 0)
    # caret (also what a bare version means)
    if major > 0 or minor is None:
        return low, (major + 1, 0, 0)
    if minor > 0 or patch is None:
        return low, (0, minor + 1, 0)
    return low, (0, 0, patch + 1)


def satisfies(version: str, requirement: str) -> bool:
    """Whether `version` satisfies a Cargo or npm requirement.

    Handles `^ ~ = >= <= > <`, bare versions, `*` and `x` wildcards, comma
    or space separated comparators, and npm's `||`. A prerelease version
    satisfies only a requirement that names a prerelease. Raises ValueError
    for a form it does not understand (hyphen ranges, tags, URLs): the
    caller then leaves the package alone rather than guess.
    """
    key = parse_version(version)
    if key is None:
        raise ValueError(f"not a version: {version!r}")
    triple = key[:3]
    pre = is_prerelease(version)

    for alternative in requirement.split("||"):
        text = alternative.strip()
        if text in ("", "*", "x", "X", "latest"):
            if not pre:
                return True
            continue
        if " - " in text:
            raise ValueError(f"unsupported requirement: {requirement!r}")
        # `>= 1.2` writes the operator apart from its version.
        text = re.sub(r"(\^|~|>=|<=|>|<|=)\s+", r"\1", text)
        parts = [p for p in re.split(r"[,\s]+", text) if p]
        ok = True
        for part in parts:
            m = COMPARATOR_RE.match(part)
            if m is None:
                raise ValueError(f"unsupported requirement: {requirement!r}")
            op, a, b, c, req_pre = m.groups()
            op = op or "^"
            if a in ("*", "x", "X"):
                ok = ok and not pre
                continue
            major = int(a)
            minor = None if b in (None, "*", "x", "X") else int(b)
            patch = None if c in (None, "*", "x", "X") else int(c)
            if pre and not (req_pre and (major, minor, patch) == triple):
                ok = False
                break
            if op == "^" and (b in ("*", "x", "X") or c in ("*", "x", "X")):
                op = "="  # `1.2.*` pins the minor; a caret would also admit 1.3
            if op in ("^", "~", "="):
                low, high = _bounds(op, major, minor, patch)
                ok = ok and triple >= low and (high is None or triple < high)
            else:
                point = (major, minor or 0, patch or 0)
                if op == ">=":
                    ok = ok and triple >= point
                elif op == ">":
                    ok = ok and triple > point
                elif op == "<=":
                    ok = ok and triple <= point
                else:
                    ok = ok and triple < point
        if ok:
            return True
    return False


# ---------------------------------------------------------------- registries


def http(url: str, *, headers: dict[str, str] | None = None) -> tuple[int, str]:
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, **(headers or {})})
    try:
        with urllib.request.urlopen(request, timeout=HTTP_TIMEOUT) as response:
            return response.status, response.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as exc:
        return exc.code, exc.read().decode("utf-8", "replace")


def get_json(url: str, what: str, fetch: Fetch = http) -> Optional[dict]:
    """The JSON at `url`, or None for a 404. Any other non-200 stops the run."""
    status, body = fetch(url)
    if status == 404:
        return None
    if status != 200:
        raise RegistryError(f"{what}: the registry answered HTTP {status}")
    return json.loads(body)


class RegistryError(Exception):
    pass


def release_packages(kind: str, tree: Path = REPO_ROOT) -> list[str]:
    channels = load_channels(tree / "ci" / "release-channels.toml")
    return [c.package for c in channels if c.kind == kind and c.expected_version == "tag"]


class Package:
    """What marking needs to know about one package: its versions and what is already marked."""

    def __init__(self, name: str, versions: dict[str, bool], dependencies: dict[str, list[str]]):
        self.name = name
        # version -> already marked (yanked / deprecated)
        self.versions = versions
        # name of another package of the release -> requirements the newest version puts on it
        self.dependencies = dependencies


def crates_versions(name: str, fetch: Fetch = http) -> Optional[dict[str, bool]]:
    """Every version of `name` on crates.io, mapped to whether it is yanked."""
    data = get_json(f"{CRATES_API}/{name}", f"crates.io {name}", fetch)
    if data is None:
        return None
    return {v["num"]: bool(v["yanked"]) for v in data["versions"]}


def crates_info(name: str, current: str, siblings: set[str], fetch: Fetch = http) -> Optional[Package]:
    """crates.io's view of `name`; None when it does not serve `current`."""
    versions = crates_versions(name, fetch)
    if versions is None or current not in versions or versions[current]:
        return None
    deps = get_json(f"{CRATES_API}/{name}/{current}/dependencies", f"crates.io {name} {current} dependencies", fetch)
    requirements: dict[str, list[str]] = {}
    for dep in (deps or {}).get("dependencies", []):
        if dep.get("kind") == "dev" or dep["crate_id"] not in siblings:
            continue
        requirements.setdefault(dep["crate_id"], []).append(dep["req"])
    return Package(name, versions, requirements)


def npm_info(name: str, current: str, siblings: set[str], fetch: Fetch = http) -> Optional[Package]:
    """npm's view of `name`; None when it does not serve `current`."""
    data = get_json(f"{NPM_REGISTRY}/{name.replace('/', '%2f')}", f"npm {name}", fetch)
    if data is None or current not in data.get("versions", {}):
        return None
    versions = {num: bool(meta.get("deprecated")) for num, meta in data["versions"].items()}
    requirements: dict[str, list[str]] = {}
    meta = data["versions"][current]
    for field in ("dependencies", "optionalDependencies", "peerDependencies"):
        for dep, req in (meta.get(field) or {}).items():
            if dep in siblings:
                requirements.setdefault(dep, []).append(req)
    return Package(name, versions, requirements)


def required_by(packages: dict[str, Package], name: str, version: str) -> Optional[str]:
    """The package whose newest version requires `name` at `version`, if any."""
    for other in packages.values():
        for requirement in other.dependencies.get(name, []):
            if satisfies(version, requirement):
                return f"{other.name} requires {name} {requirement}"
    return None


Plan = list[tuple[str, str]]  # (package, version) to mark


def build_plan(
    names: list[str], current: str, info: Callable[[str, str, set[str]], Optional[Package]]
) -> tuple[Plan, list[str], list[str]]:
    """What to mark: `(plan, notes, skipped_packages)`."""
    siblings = set(names)
    packages: dict[str, Package] = {}
    notes: list[str] = []
    for name in names:
        package = info(name, current, siblings)
        if package is None:
            notes.append(f"{name}: the registry does not serve {current}; leaving every version of it as it is")
        else:
            packages[name] = package

    plan: Plan = []
    skipped: list[str] = []
    for name, package in packages.items():
        for version in older_versions(list(package.versions), current):
            if package.versions[version]:
                continue
            try:
                blocker = required_by(packages, name, version)
            except ValueError as exc:
                notes.append(f"{name}: {exc}; leaving it as it is")
                skipped.append(name)
                break
            if blocker:
                notes.append(f"{name} {version}: kept, {blocker}")
                continue
            plan.append((name, version))
    return plan, notes, skipped


def build_retired_plan(
    retired: dict[str, str],
    current: str,
    info: Callable[[str, str, set[str]], Optional[Package]],
    versions_of: Callable[[str], Optional[dict[str, bool]]],
) -> tuple[Plan, list[str]]:
    """What to mark among the retired crates: `(plan, notes)`."""
    plan: Plan = []
    notes: list[str] = []
    for name, successor in retired.items():
        if info(successor, current, set()) is None:
            notes.append(f"{name}: the registry does not serve {successor} {current}; leaving every version of it as it is")
            continue
        versions = versions_of(name) or {}
        plan.extend((name, version) for version in older_versions(list(versions), current) if not versions[version])
    return plan, notes


# ---------------------------------------------------------------- marking


def _run(cmd: list[str], env: dict[str, str]) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, env={**os.environ, **env}, capture_output=True, text=True)


def summary(lines: list[str]) -> None:
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as handle:
            handle.write("\n".join(lines) + "\n")


def registry_reason(output: str) -> str:
    """The reason the registry gave, as it said it (npm's `npm error` lines when present)."""
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    npm = [re.sub(r"^npm (error|ERR!)\s*", "", line) for line in lines if re.match(r"npm (error|ERR!)", line)]
    npm = [line for line in npm if line and not line.startswith("A complete log")]
    return " | ".join(npm or lines)[:REASON_LIMIT]


def rejected_message(registry: str, store_name: str, detail: str) -> str:
    reason = registry_reason(detail)
    if TWO_FACTOR.search(detail):
        hint = (
            f"The registry wants two-factor authentication, which is a setting, not an expiry: renewing {store_name} will not help by itself. "
            f"Check that the token has \"Bypass 2FA\" turned on and that the package's Publishing access allows tokens "
            f"(not \"Require two-factor authentication and disallow tokens\"), then run the \"Mark older versions\" workflow for this release again."
        )
    else:
        hint = (
            f"Check {store_name} (it may be expired, revoked, or missing the needed scope or package access); "
            f"fix or recreate it as the environment secret {store_name}, then run the \"Mark older versions\" workflow for this release again."
        )
    return (
        f"{registry} rejected {store_name}: the older versions were NOT marked. "
        f"The release itself is unaffected. Registry said: {reason} -- {hint}"
    )


def mark(
    plan: Plan,
    command: Callable[[str, str], list[str]],
    env: dict[str, str],
    registry: str,
    store_name: str,
    dry_run: bool,
    run: Runner = _run,
) -> int:
    """Run `command(package, version)` for each entry; the exit code of the step."""
    failed = 0
    for name, version in plan:
        if dry_run:
            print(f"would mark {name} {version}", flush=True)
            continue
        result = run(command(name, version), env)
        output = (result.stdout or "") + (result.stderr or "")
        if result.returncode == 0:
            print(f"marked {name} {version}", flush=True)
            continue
        if AUTH_FAILURE.search(output):
            message = rejected_message(registry, store_name, output)
            print(f"::error::{message}", flush=True)
            summary([f"### {registry}: token rejected", "", message])
            return 1
        failed += 1
        print(f"::error::could not mark {name} {version}: {output.strip()[:300]}", flush=True)
    return 1 if failed else 0


def check_token(env_name: str, store_name: str, registry: str, dry_run: bool) -> bool:
    if dry_run or os.environ.get(env_name):
        return True
    message = (
        f"{registry}: {store_name} is not set in this environment, so the older versions were NOT marked. "
        f"The release itself is unaffected. Store it as the environment secret {store_name}."
    )
    print(f"::error::{message}", flush=True)
    summary([f"### {registry}: no token", "", message])
    return False


def report_plan(label: str, plan: Plan, notes: list[str], dry_run: bool) -> None:
    for note in notes:
        print(f"::notice::{note}", flush=True)
    verb = "to mark" if not dry_run else "would be marked"
    print(f"{label}: {len(plan)} version(s) {verb}", flush=True)
    summary([f"### {label}", "", f"{len(plan)} version(s) {verb}"] + [f"- {n} {v}" for n, v in plan] + [""] + [f"- {n}" for n in notes])


def cmd_crates(args: argparse.Namespace) -> int:
    names = release_packages("crates-io")
    plan, notes, _ = build_plan(names, args.version, crates_info)
    retired_plan, retired_notes = build_retired_plan(RETIRED_CRATES, args.version, crates_info, crates_versions)
    plan += retired_plan
    notes += retired_notes
    report_plan("crates.io", plan, notes, args.dry_run)
    if not plan or not check_token("CARGO_REGISTRY_TOKEN", "CARGO_YANK_TOKEN", "crates.io", args.dry_run):
        return 0 if not plan else 1
    return mark(
        plan,
        lambda name, version: ["cargo", "yank", "--version", version, name],
        {},
        "crates.io",
        "CARGO_YANK_TOKEN",
        args.dry_run,
    )


def cmd_npm(args: argparse.Namespace) -> int:
    names = release_packages("npm")
    plan, notes, _ = build_plan(names, args.version, npm_info)
    report_plan("npm", plan, notes, args.dry_run)
    if not plan or not check_token("NODE_AUTH_TOKEN", "NPM_DEPRECATE_TOKEN", "npm", args.dry_run):
        return 0 if not plan else 1
    with tempfile.TemporaryDirectory() as directory:
        # The token comes from the environment, so it is never written to disk.
        npmrc = Path(directory) / ".npmrc"
        npmrc.write_text("//registry.npmjs.org/:_authToken=${NODE_AUTH_TOKEN}\n", encoding="utf-8")
        return mark(
            plan,
            lambda name, version: ["npm", "deprecate", f"{name}@{version}", DEPRECATION_MESSAGE],
            {"NPM_CONFIG_USERCONFIG": str(npmrc)},
            "npm",
            "NPM_DEPRECATE_TOKEN",
            args.dry_run,
        )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    for name, handler in (("crates", cmd_crates), ("npm", cmd_npm)):
        p = sub.add_parser(name)
        p.add_argument("--version", required=True, help="the release just published, without the leading v (0.10.0)")
        p.add_argument("--dry-run", action="store_true", help="print the plan, mark nothing, need no token")
        p.set_defaults(handler=handler)
    args = parser.parse_args(argv)
    if parse_version(args.version) is None:
        print(f"::error::not a version: {args.version!r}", file=sys.stderr)
        return 1
    try:
        return args.handler(args)
    except RegistryError as exc:
        print(f"::error::{exc}", flush=True)
        return 1


if __name__ == "__main__":
    sys.exit(main())
