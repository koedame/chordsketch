"""Tests for scripts/maven-central-upload.py, against a local stand-in for the Portal.

The key is made for the run and the Portal is an HTTP server in this process;
nothing leaves the machine.

    python3 -m unittest -v scripts/test_maven_central_upload.py
"""

from __future__ import annotations

import base64
import contextlib
import email
import hashlib
import importlib.util
import io
import json
import os
import shutil
import subprocess
import tempfile
import threading
import unittest
import urllib.parse
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest import mock

SCRIPT = Path(__file__).resolve().parent / "maven-central-upload.py"
spec = importlib.util.spec_from_file_location("maven_central_upload", SCRIPT)
upload = importlib.util.module_from_spec(spec)
spec.loader.exec_module(upload)

VERSION = "1.2.3"
PASSWORD = "throwaway passphrase"
PORTAL_PASSWORD = "portal-password-for-this-test"
POM = (
    '<project xmlns="http://maven.apache.org/POM/4.0.0"><groupId>me.koeda</groupId>'
    f"<artifactId>chordsketch</artifactId><version>{VERSION}</version></project>"
)


def gpg(home: str, *arguments: str) -> bytes:
    return subprocess.run(
        ["gpg", "--homedir", home, "--batch", "--pinentry-mode", "loopback", "--passphrase", PASSWORD, *arguments],
        check=True,
        capture_output=True,
    ).stdout


class Portal(BaseHTTPRequestHandler):
    def log_message(self, *arguments):
        pass

    def answer(self, status: int, body: bytes = b"") -> None:
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        url = urllib.parse.urlsplit(self.path)
        query = dict(urllib.parse.parse_qsl(url.query))
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        self.server.requests.append(("POST", url.path, query, self.headers["Authorization"]))
        if url.path == "/api/v1/publisher/upload":
            message = email.message_from_bytes(f"Content-Type: {self.headers['Content-Type']}\r\n\r\n".encode() + body)
            (part,) = message.get_payload()
            self.server.bundle = part.get_payload(decode=True)
            self.server.part_name = part.get_param("name", header="content-disposition")
            self.answer(201, b"deployment-1")
        else:
            self.answer(200, json.dumps(self.server.verdict).encode())

    def do_DELETE(self):
        self.server.requests.append(("DELETE", self.path, {}, self.headers["Authorization"]))
        self.answer(204)


@unittest.skipUnless(shutil.which("gpg"), "gpg is not installed")
class UploadTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.home = tempfile.mkdtemp(prefix="test-gpg-")
        gpg(cls.home, "--quick-gen-key", "Test <test@example.invalid>", "ed25519", "sign", "never")
        cls.key = gpg(cls.home, "--armor", "--export-secret-keys").decode()

    @classmethod
    def tearDownClass(cls):
        subprocess.run(["gpgconf", "--homedir", cls.home, "--kill", "all"], capture_output=True)
        shutil.rmtree(cls.home, ignore_errors=True)

    def setUp(self):
        self.directory = Path(tempfile.mkdtemp(prefix="publication-"))
        self.addCleanup(shutil.rmtree, self.directory)
        for name in upload.publication_names(VERSION):
            (self.directory / name).write_text(POM if name.endswith(".pom") else f"content of {name}")
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Portal)
        self.server.requests, self.server.bundle, self.server.verdict = [], None, {}
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)

    def run_upload(self, *arguments: str, version: str = VERSION, **environment: str) -> tuple[int, str]:
        env = {
            "CENTRAL_PORTAL_USERNAME": "user",
            "CENTRAL_PORTAL_PASSWORD": PORTAL_PASSWORD,
            "GPG_SIGNING_KEY": self.key,
            "GPG_SIGNING_PASSWORD": PASSWORD,
        } | environment
        output = io.StringIO()
        url = f"http://127.0.0.1:{self.server.server_address[1]}"
        with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            status = upload.main([str(self.directory), "--version", version, "--url", url, "--poll-seconds", "0", *arguments])
        return status, output.getvalue()

    def test_publication_is_uploaded_then_every_file_is_signed_and_checksummed(self):
        status, output = self.run_upload()
        self.assertEqual(status, 0, output)
        ((method, path, query, authorization),) = self.server.requests
        self.assertEqual((method, path, query["publishingType"]), ("POST", "/api/v1/publisher/upload", "AUTOMATIC"))
        self.assertEqual(authorization, "Bearer " + base64.b64encode(f"user:{PORTAL_PASSWORD}".encode()).decode())
        self.assertEqual(self.server.part_name, "bundle")
        prefix = f"me/koeda/chordsketch/{VERSION}/"
        with zipfile.ZipFile(io.BytesIO(self.server.bundle)) as archive:
            names = set(archive.namelist())
            signed = [name for file in upload.publication_names(VERSION) for name in (file, f"{file}.asc")]
            self.assertEqual(names, {prefix + name + suffix for name in signed for suffix in ("", ".md5", ".sha1", ".sha256", ".sha512")})
            for file in upload.publication_names(VERSION):
                data = archive.read(prefix + file)
                self.assertEqual(data, (self.directory / file).read_bytes())
                self.assertEqual(archive.read(prefix + file + ".sha1").decode(), hashlib.sha1(data).hexdigest())
                signature = Path(self.home) / f"{file}.asc"
                signature.write_bytes(archive.read(prefix + file + ".asc"))
                gpg(self.home, "--verify", str(signature), str(self.directory / file))
        for secret in (PORTAL_PASSWORD, PASSWORD, authorization):
            self.assertNotIn(secret, output)

    def test_key_is_given_without_armor_lines_then_it_still_signs(self):
        lines = self.key.strip().splitlines()[1:-1]
        bare = "".join(line for line in lines if line and not line.startswith("=") and ":" not in line)
        status, output = self.run_upload(GPG_SIGNING_KEY=bare)
        self.assertEqual(status, 0, output)

    def test_passphrase_is_wrong_then_nothing_is_uploaded(self):
        status, output = self.run_upload(GPG_SIGNING_PASSWORD="not the passphrase")
        self.assertEqual(status, 1, output)
        self.assertEqual(self.server.requests, [])

    def test_directory_holds_an_extra_file_then_nothing_is_uploaded(self):
        (self.directory / "extra.jar").write_text("")
        status, output = self.run_upload()
        self.assertEqual(status, 1, output)
        self.assertEqual(self.server.requests, [])

    def test_pom_is_for_another_version_then_nothing_is_uploaded(self):
        (self.directory / f"chordsketch-{VERSION}.pom").write_text(POM.replace(VERSION, "9.9.9"))
        status, output = self.run_upload()
        self.assertEqual(status, 1, output)
        self.assertEqual(self.server.requests, [])

    def test_validate_only_and_the_bundle_validates_then_it_is_dropped_unpublished(self):
        self.server.verdict = {"deploymentState": "VALIDATED"}
        status, output = self.run_upload("--validate-only")
        self.assertEqual(status, 0, output)
        self.assertEqual(self.server.requests[0][2]["publishingType"], "USER_MANAGED")
        self.assertEqual([(m, p) for m, p, _, _ in self.server.requests[1:]], [
            ("POST", "/api/v1/publisher/status"),
            ("DELETE", "/api/v1/publisher/deployment/deployment-1"),
        ])

    def test_validate_only_and_the_version_is_already_published_then_it_passes(self):
        self.server.verdict = {
            "deploymentState": "FAILED",
            "errors": {"pkg:maven/me.koeda/chordsketch@1.2.3": ["Component with package url already exists"]},
        }
        status, output = self.run_upload("--validate-only")
        self.assertEqual(status, 0, output)
        self.assertEqual(self.server.requests[-1][0], "DELETE")

    def test_validate_only_and_the_bundle_is_rejected_then_it_fails_and_is_dropped(self):
        self.server.verdict = {"deploymentState": "FAILED", "errors": {"a": ["Component already exists", "Invalid signature"]}}
        status, output = self.run_upload("--validate-only")
        self.assertEqual(status, 1, output)
        self.assertEqual(self.server.requests[-1][0], "DELETE")

    def test_url_is_not_https_and_not_this_machine_then_the_token_is_not_sent(self):
        with self.assertRaises(upload.Failure):
            upload.Portal("http://example.invalid", "user", "token")


if __name__ == "__main__":
    unittest.main()
