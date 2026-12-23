"""Deterministic transport and archive negative cases; no GitHub credentials."""
import hashlib
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch, Mock

from download_artifact import (
    ATTEMPTS, RETRY_DELAY, DownloadError, Retryable, curl_request,
    download_zip, verify_and_extract,
)


class DownloadTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.archive = self.root / "test.zip"
        self.api = "https://api.github.com/repos/owner/repo/actions/artifacts/1/zip"
        self.signed = "https://storage.example.test/download?signature=fixture"

    def test_retry_missing_then_download_without_token(self):
        calls = []

        def request(url, destination, token=None):
            calls.append((url, token))
            if len(calls) == 1:
                raise Retryable("HTTP 404")
            if url == self.api:
                return 302, self.signed
            Path(destination).write_bytes(b"fixture")
            return 200, ""

        sleep = Mock()
        download_zip(self.api, "fixture-token", self.archive, request, sleep)
        self.assertEqual(calls, [
            (self.api, "fixture-token"), (self.api, "fixture-token"),
            (self.signed, None),
        ])
        sleep.assert_called_once_with(RETRY_DELAY)

    def test_retry_storage_failure_requests_fresh_redirect(self):
        calls = []

        def request(url, destination, token=None):
            calls.append(url)
            if url == self.api:
                return 302, self.signed
            if len(calls) == 2:
                Path(destination).write_bytes(b"partial")
                raise Retryable("curl exit=28")
            self.assertFalse(Path(destination).exists())
            Path(destination).write_bytes(b"complete")
            return 200, ""

        download_zip(self.api, "fixture-token", self.archive, request, Mock())
        self.assertEqual(calls, [self.api, self.signed, self.api, self.signed])
        self.assertEqual(self.archive.read_bytes(), b"complete")

    def test_exhausted_retries_fail(self):
        request = Mock(side_effect=Retryable("HTTP 404"))
        sleep = Mock()
        with self.assertRaisesRegex(DownloadError, "budget exhausted"):
            download_zip(self.api, "fixture-token", self.archive, request, sleep)
        self.assertEqual(request.call_count, ATTEMPTS)
        self.assertEqual(sleep.call_count, ATTEMPTS - 1)

    def test_nonretryable_error_and_insecure_redirect_fail(self):
        for response in [(403, ""), (302, "http://storage.example.test/a")]:
            request = Mock(return_value=response)
            sleep = Mock()
            with self.assertRaises(DownloadError):
                download_zip(self.api, "fixture-token", self.archive, request, sleep)
            request.assert_called_once()
            sleep.assert_not_called()

    def test_curl_does_not_forward_token_or_follow_redirects(self):
        with patch("download_artifact.subprocess.run") as run:
            run.return_value = Mock(returncode=0, stdout=f"302\n{self.signed}")
            self.assertEqual(curl_request(self.api, self.archive, "fixture-token"),
                             (302, self.signed))
            args, kwargs = run.call_args
            self.assertNotIn("fixture-token", " ".join(args[0]))
            self.assertNotIn("--location", args[0])
            self.assertIn("Authorization: Bearer fixture-token", kwargs["input"])
            run.return_value = Mock(returncode=0, stdout="200\n")
            curl_request(self.signed, self.archive)
            self.assertIsNone(run.call_args.kwargs["input"])
            self.assertNotIn("--header", run.call_args.args[0])

    def make_zip(self, extra=None, missing=None, suffix=""):
        names = [
            f"{profile}/{binary}{suffix}"
            for profile in ("debug", "release")
            for binary in ("lanlink", "lanlink-daemon")
        ] + [
            "debug/build-info.txt", "release/build-info.txt",
            "debug/daemon-build-info.txt", "release/daemon-build-info.txt",
            "BUILD-MANIFEST.txt", "SHA256SUMS", "LICENSE",
        ]
        if missing:
            names.remove(missing)
        with zipfile.ZipFile(self.archive, "w") as bundle:
            for name in names:
                bundle.writestr(name, b"fixture")
            if extra:
                bundle.writestr(extra, b"unwanted")
        return hashlib.sha256(self.archive.read_bytes()).hexdigest()

    def test_matching_zip_extracts_expected_files(self):
        digest = self.make_zip()
        dest = self.root / "download"
        verify_and_extract(self.archive, digest, dest, "lanlink")
        self.assertEqual((dest / "release/lanlink").read_bytes(), b"fixture")
        self.assertEqual((dest / "release/lanlink-daemon").read_bytes(), b"fixture")

    def test_windows_binary_names(self):
        digest = self.make_zip(suffix=".exe")
        dest = self.root / "download"
        verify_and_extract(self.archive, digest, dest, "lanlink.exe")
        self.assertEqual((dest / "debug/lanlink-daemon.exe").read_bytes(), b"fixture")

    def test_missing_daemon_or_build_info_rejected(self):
        for missing in ("debug/lanlink-daemon", "release/daemon-build-info.txt"):
            digest = self.make_zip(missing=missing)
            dest = self.root / "download"
            with self.assertRaisesRegex(DownloadError, "ZIP contents"):
                verify_and_extract(self.archive, digest, dest, "lanlink")
            self.assertFalse(dest.exists())

    def test_digest_mismatch_fails_without_extracting(self):
        self.make_zip()
        dest = self.root / "download"
        with self.assertRaisesRegex(DownloadError, "SHA-256"):
            verify_and_extract(self.archive, "0" * 64, dest, "lanlink")
        self.assertFalse(dest.exists())

    def test_unexpected_entry_fails_without_extracting(self):
        digest = self.make_zip("../outside")
        dest = self.root / "download"
        with self.assertRaisesRegex(DownloadError, "ZIP contents"):
            verify_and_extract(self.archive, digest, dest, "lanlink")
        self.assertFalse(dest.exists())


if __name__ == "__main__":
    unittest.main()
