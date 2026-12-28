#!/usr/bin/env python3
"""Sign a built Maven publication and upload it to the Central Portal.

    python3 scripts/maven-central-upload.py <directory> --version 1.2.3

<directory> holds the five files of the `me.koeda:chordsketch` publication,
as `gradlew publishToMavenLocal` writes them, without signatures. The files
are signed with `gpg`, checksummed, zipped in the Maven repository layout and
sent to the Central Portal's Publisher API
(https://central.sonatype.org/publish/publish-portal-api/).

This is what kotlin.yml's `publish` job runs. It uses the standard library and
`gpg` only, so the job that holds the signing key and the Portal token runs no
build tool and downloads no package.

The upload asks for automatic publishing and returns once the Portal has
accepted the bundle; validation and publishing continue on the Portal.
`--validate-only` instead uploads without publishing, waits for the Portal's
verdict and drops the deployment. A version that is already published passes,
since that is the only complaint a released tag can draw.

Environment: CENTRAL_PORTAL_USERNAME, CENTRAL_PORTAL_PASSWORD,
GPG_SIGNING_KEY (a secret key, ASCII-armored or the armor's base64 alone,
both of which Gradle's signing plugin takes), GPG_SIGNING_PASSWORD (may be
empty).
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
import zipfile
from pathlib import Path
from xml.etree import ElementTree

GROUP = "me.koeda"
ARTIFACT = "chordsketch"
PORTAL = "https://central.sonatype.com"
CHECKSUMS = ("md5", "sha1", "sha256", "sha512")
REQUIRED = ("CENTRAL_PORTAL_USERNAME", "CENTRAL_PORTAL_PASSWORD", "GPG_SIGNING_KEY")


class Failure(Exception):
    """A reason to stop, printed without a traceback."""


def publication_names(version: str) -> list[str]:
    base = f"{ARTIFACT}-{version}"
    return [f"{base}.pom", f"{base}.module", f"{base}.jar", f"{base}-sources.jar", f"{base}-javadoc.jar"]


def require_publication(directory: Path, version: str) -> list[Path]:
    """The files to upload, refusing anything missing, extra or for other coordinates."""
    expected = sorted(publication_names(version))
    found = sorted(entry.name for entry in directory.iterdir())
    if found != expected:
        raise Failure(f"{directory} must hold exactly {expected}, not {found}")
    pom = ElementTree.parse(directory / f"{ARTIFACT}-{version}.pom").getroot()
    namespace = {"m": "http://maven.apache.org/POM/4.0.0"}
    coordinates = tuple(pom.findtext(f"m:{field}", namespaces=namespace) for field in ("groupId", "artifactId", "version"))
    if coordinates != (GROUP, ARTIFACT, version):
        raise Failure(f"the pom is for {coordinates}, not {(GROUP, ARTIFACT, version)}")
    return [directory / name for name in publication_names(version)]


def gpg(home: str, arguments: list[str], stdin: bytes = b"") -> str:
    result = subprocess.run(["gpg", "--homedir", home, "--batch", "--no-tty", *arguments], input=stdin, capture_output=True)
    if result.returncode != 0:
        raise Failure(f"gpg {arguments[-1]} failed:\n{result.stderr.decode(errors='replace').strip()}")
    return result.stdout.decode(errors="replace")


def key_bytes(key: str) -> bytes:
    """The secret key as gpg imports it, restoring the binary form of a key given without armor lines."""
    if "-----BEGIN" in key:
        return key.encode()
    body = "".join(line.strip() for line in key.splitlines() if not line.startswith("="))
    try:
        return base64.b64decode(body, validate=True)
    except ValueError:
        raise Failure("GPG_SIGNING_KEY is neither ASCII-armored nor base64") from None


def signing_key_arguments(listing: str) -> list[str]:
    """Name the primary key when it can sign; otherwise leave the choice to gpg.

    Gradle's signing plugin, which signed earlier releases, uses the primary
    key. Lower-case letters in the capability field of a `sec` record are the
    primary key's own.
    """
    records = [line.split(":") for line in listing.splitlines()]
    for index, record in enumerate(records):
        if record[0] == "sec":
            if "s" not in record[11]:
                return []
            fingerprint = next(r[9] for r in records[index:] if r[0] == "fpr")
            return ["--local-user", f"{fingerprint}!"]
    raise Failure("GPG_SIGNING_KEY holds no secret key")


def sign(files: list[Path], key: str, password: str, output: Path) -> dict[str, bytes]:
    """An armored detached signature of each file, by file name."""
    home = tempfile.mkdtemp(prefix="maven-gpg-")
    try:
        gpg(home, ["--import"], stdin=key_bytes(key))
        chosen = signing_key_arguments(gpg(home, ["--with-colons", "--list-secret-keys"]))
        signatures = {}
        for file in files:
            signature = output / f"{file.name}.asc"
            gpg(
                home,
                [*chosen, "--pinentry-mode", "loopback", "--passphrase-fd", "0", "--digest-algo", "SHA512",
                 "--armor", "--output", str(signature), "--detach-sign", str(file)],
                stdin=f"{password}\n".encode(),
            )
            gpg(home, ["--verify", str(signature), str(file)])
            signatures[signature.name] = signature.read_bytes()
        return signatures
    finally:
        subprocess.run(["gpgconf", "--homedir", home, "--kill", "all"], capture_output=True)
        shutil.rmtree(home, ignore_errors=True)


def bundle(files: list[Path], signatures: dict[str, bytes], version: str) -> bytes:
    """A zip in the repository layout: each file and signature with its checksums."""
    contents = {file.name: file.read_bytes() for file in files} | signatures
    prefix = f"{GROUP.replace('.', '/')}/{ARTIFACT}/{version}"
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, data in sorted(contents.items()):
            archive.writestr(f"{prefix}/{name}", data)
            for algorithm in CHECKSUMS:
                archive.writestr(f"{prefix}/{name}.{algorithm}", hashlib.new(algorithm, data).hexdigest())
    return buffer.getvalue()


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """A redirect would carry the token to wherever it points."""

    def redirect_request(self, *arguments):
        return None


class Portal:
    def __init__(self, url: str, username: str, password: str):
        target = urllib.parse.urlsplit(url)
        if target.scheme != "https" and target.hostname not in ("127.0.0.1", "localhost"):
            raise Failure(f"refusing to send the Portal token to {url}: not https")
        self.url = url.rstrip("/")
        self.token = base64.b64encode(f"{username}:{password}".encode()).decode()
        self.opener = urllib.request.build_opener(NoRedirect)

    def request(self, method: str, path: str, body: bytes = b"", content_type: str = "") -> bytes:
        headers = {"Authorization": f"Bearer {self.token}"}
        if content_type:
            headers["Content-Type"] = content_type
        request = urllib.request.Request(self.url + path, data=body or None, headers=headers, method=method)
        try:
            with self.opener.open(request, timeout=300) as response:
                return response.read()
        except urllib.error.HTTPError as error:
            raise Failure(f"{method} {path} answered {error.code}: {error.read(4000).decode(errors='replace')}") from None
        except urllib.error.URLError as error:
            raise Failure(f"{method} {path} failed: {error.reason}") from None

    def upload(self, data: bytes, name: str, publishing_type: str) -> str:
        boundary = uuid.uuid4().hex
        body = b"".join(
            (
                f"--{boundary}\r\n".encode(),
                b'Content-Disposition: form-data; name="bundle"; filename="central-bundle.zip"\r\n',
                b"Content-Type: application/octet-stream\r\n\r\n",
                data,
                f"\r\n--{boundary}--\r\n".encode(),
            )
        )
        query = urllib.parse.urlencode({"publishingType": publishing_type, "name": name})
        answer = self.request("POST", f"/api/v1/publisher/upload?{query}", body, f"multipart/form-data; boundary={boundary}")
        deployment = answer.decode().strip()
        if not deployment:
            raise Failure("the Portal accepted the upload but returned no deployment id")
        return deployment

    def status(self, deployment: str) -> dict:
        query = urllib.parse.urlencode({"id": deployment})
        return json.loads(self.request("POST", f"/api/v1/publisher/status?{query}"))

    def drop(self, deployment: str) -> None:
        self.request("DELETE", f"/api/v1/publisher/deployment/{urllib.parse.quote(deployment)}")


def messages(errors: object) -> list[str]:
    """Every message in the `errors` of a failed deployment, whatever its nesting."""
    if isinstance(errors, str):
        return [errors]
    if isinstance(errors, dict):
        return [message for value in errors.values() for message in messages(value)]
    if isinstance(errors, list):
        return [message for value in errors for message in messages(value)]
    return []


def validate(portal: Portal, deployment: str, attempts: int, wait: float) -> None:
    """Wait for the Portal's verdict on an unpublished deployment, then drop it."""
    for _ in range(attempts):
        answer = portal.status(deployment)
        state = answer.get("deploymentState")
        print(f"deployment {deployment}: {state}", flush=True)
        if state in ("VALIDATED", "FAILED"):
            break
        time.sleep(wait)
    else:
        raise Failure(f"deployment {deployment} was not validated in time; drop it on the Portal")
    portal.drop(deployment)
    print(f"deployment {deployment}: dropped", flush=True)
    if state == "VALIDATED":
        return
    found = messages(answer.get("errors"))
    if found and all("already exists" in message for message in found):
        print("The only complaint is that this version is already published.")
        return
    raise Failure(f"the Portal rejected the bundle: {json.dumps(answer.get('errors'), indent=2)}")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--validate-only", action="store_true", help="upload, check and drop; publish nothing")
    parser.add_argument("--url", default=PORTAL, help="the Portal to talk to")
    parser.add_argument("--poll-seconds", type=float, default=10.0)
    parser.add_argument("--poll-attempts", type=int, default=90)
    args = parser.parse_args(argv)
    try:
        missing = [name for name in REQUIRED if not os.environ.get(name)]
        if missing:
            raise Failure(f"not set: {', '.join(missing)}")
        files = require_publication(args.directory, args.version)
        portal = Portal(args.url, os.environ["CENTRAL_PORTAL_USERNAME"], os.environ["CENTRAL_PORTAL_PASSWORD"])
        with tempfile.TemporaryDirectory(prefix="maven-asc-") as scratch:
            signatures = sign(files, os.environ["GPG_SIGNING_KEY"], os.environ.get("GPG_SIGNING_PASSWORD", ""), Path(scratch))
            data = bundle(files, signatures, args.version)
        name = f"{GROUP}-{ARTIFACT}-{args.version}"
        deployment = portal.upload(data, name, "USER_MANAGED" if args.validate_only else "AUTOMATIC")
        print(f"uploaded {len(files)} files of {GROUP}:{ARTIFACT}:{args.version} as deployment {deployment}", flush=True)
        if args.validate_only:
            validate(portal, deployment, args.poll_attempts, args.poll_seconds)
    except Failure as failure:
        print(f"::error::{failure}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
