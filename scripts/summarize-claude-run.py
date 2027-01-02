#!/usr/bin/env python3
"""List the tool calls Claude made in a `claude.yml` run, without any tool output.

The `anthropics/claude-code-action` step writes every message of the session
to an execution file, but the job log does not list the tool calls. This
script reads that file and writes a short plain-text record: one line per tool
call with the tool, its main argument (the command for Bash, the path for file
tools) and whether the call went through, was denied or failed. `claude.yml`
uploads the record as a workflow artifact, so that a denied call can be seen
and the allow list adjusted.

The artifact is readable outside the project, so the record is kept narrow:

* Tool results are never copied. Only the calls Claude made are.
* Strings shaped like a credential (GitHub tokens, API keys, authorization
  headers, `user:password@` URLs, `NAME_TOKEN=value` assignments) are replaced
  with a marker before they are written.
* Each argument is cut to a fixed length.

Usage: summarize-claude-run.py EXECUTION_FILE OUTPUT_FILE

It always exits 0 so that writing the record never fails the job.
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path
from typing import Any

MAX_ARGUMENT_LENGTH = 300
MAX_CALLS = 2000
REDACTED = "<redacted>"

SECRET_PATTERNS = (
    re.compile(r"\bgh[pousr]_[A-Za-z0-9]{16,}"),
    re.compile(r"\bgithub_pat_[A-Za-z0-9_]{16,}"),
    re.compile(r"\bsk-ant-[A-Za-z0-9_-]{8,}"),
    re.compile(r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b"),
    re.compile(r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}"),
    re.compile(r"(?i)\b(?:bearer|basic)\s+[A-Za-z0-9+/=._~-]{16,}"),
    re.compile(r"(?i)\bx-access-token:\S+"),
    re.compile(r"(?i)\b(?:authorization|extraheader)\b[^\s=]*[=:]\s*\S+"),
    re.compile(r"(?<=://)[^/\s:@]+:[^/\s@]+(?=@)"),
)
ASSIGNMENT = re.compile(
    r"(?i)\b([A-Z0-9_]*(?:TOKEN|SECRET|PASSWORD|PASSWD|(?<![A-Z])PAT(?![A-Z])|API_?KEY|PRIVATE_?KEY)[A-Z0-9_]*)=(\"[^\"]*\"|'[^']*'|\S+)"
)
OPAQUE = re.compile(r"(?<![A-Za-z0-9_+=-])[A-Za-z0-9_+=-]{40,}(?![A-Za-z0-9_+=-])")
HEX_DIGEST = re.compile(r"^[0-9a-f]{40}$|^[0-9a-f]{64}$")


def redact(text: str) -> str:
    """Replace every part of `text` that looks like a credential."""
    for pattern in SECRET_PATTERNS:
        text = pattern.sub(REDACTED, text)
    text = ASSIGNMENT.sub(lambda m: f"{m.group(1)}={REDACTED}", text)

    def opaque(match: re.Match[str]) -> str:
        token = match.group(0)
        if HEX_DIGEST.match(token):
            return token
        if not (re.search(r"[A-Za-z]", token) and re.search(r"[0-9]", token)):
            return token
        return REDACTED

    return OPAQUE.sub(opaque, text)


def clip(text: str) -> str:
    text = redact(text).replace("\r", "").replace("\n", "\\n")
    if len(text) > MAX_ARGUMENT_LENGTH:
        return text[:MAX_ARGUMENT_LENGTH] + f"...(+{len(text) - MAX_ARGUMENT_LENGTH} chars)"
    return text


def main_argument(name: str, tool_input: Any) -> str:
    if not isinstance(tool_input, dict):
        return ""
    if name == "Bash":
        return str(tool_input.get("command", ""))
    for key in ("file_path", "path", "pattern", "notebook_path"):
        if key in tool_input:
            return str(tool_input[key])
    return ""


def load_messages(path: Path) -> list[dict[str, Any]]:
    text = path.read_text(encoding="utf-8")
    try:
        data = json.loads(text)
    except json.JSONDecodeError:
        data = [json.loads(line) for line in text.splitlines() if line.strip()]
    if isinstance(data, dict):
        data = [data]
    return [m for m in data if isinstance(m, dict)]


def content_blocks(message: dict[str, Any]) -> list[dict[str, Any]]:
    inner = message.get("message")
    content = inner.get("content") if isinstance(inner, dict) else None
    if not isinstance(content, list):
        return []
    return [b for b in content if isinstance(b, dict)]


def summarize(messages: list[dict[str, Any]]) -> list[str]:
    calls: list[tuple[str, str, str]] = []
    errors: set[str] = set()
    answered: set[str] = set()
    denied: set[str] = set()
    result_line = ""
    for message in messages:
        kind = message.get("type")
        if kind == "assistant":
            for block in content_blocks(message):
                if block.get("type") == "tool_use":
                    calls.append(
                        (
                            str(block.get("id", "")),
                            str(block.get("name", "?")),
                            main_argument(str(block.get("name", "")), block.get("input")),
                        )
                    )
        elif kind == "user":
            for block in content_blocks(message):
                if block.get("type") == "tool_result":
                    identifier = str(block.get("tool_use_id", ""))
                    answered.add(identifier)
                    if block.get("is_error"):
                        errors.add(identifier)
        elif kind == "result":
            for denial in message.get("permission_denials") or []:
                if isinstance(denial, dict):
                    denied.add(str(denial.get("tool_use_id", "")))
            result_line = (
                f"result: {message.get('subtype', '?')}, "
                f"{message.get('num_turns', '?')} turns, "
                f"{len(message.get('permission_denials') or [])} permission denials"
            )
    lines = []
    for number, (identifier, name, argument) in enumerate(calls[:MAX_CALLS], start=1):
        if identifier in denied:
            status = "denied"
        elif identifier in errors:
            status = "error"
        elif identifier in answered:
            status = "ok"
        else:
            status = "no-result"
        suffix = f": {clip(argument)}" if argument else ""
        lines.append(f"{number:04d} {name} [{status}]{suffix}")
    if len(calls) > MAX_CALLS:
        lines.append(f"... {len(calls) - MAX_CALLS} more calls not listed")
    lines.append(f"total: {len(calls)} tool calls")
    if result_line:
        lines.append(result_line)
    return lines


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    source, destination = Path(argv[1]), Path(argv[2])
    try:
        lines = summarize(load_messages(source))
    except (OSError, ValueError) as error:
        lines = [f"no record: could not read the execution file ({type(error).__name__})"]
    try:
        destination.write_text("\n".join(lines) + "\n", encoding="utf-8")
    except OSError as error:
        print(f"could not write the record ({type(error).__name__})", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
