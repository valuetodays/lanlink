"""Download the exact uploaded Actions artifact; never substitute local binaries."""
import hashlib
import os
import re
import subprocess
import tempfile
import time
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import urlsplit

ATTEMPTS = 6
RETRY_DELAY = 5
MAX_ZIP_BYTES = 64 * 1024 * 1024
RETRY_HTTP = {404, 408, 429, 500, 502, 503, 504}
RETRY_CURL = {5, 6, 7, 18, 28, 52, 55, 56}


class DownloadError(RuntimeError):
    """Fatal verification error."""


class Retryable(DownloadError):
    """Transient lookup or transport failure."""


def https_url(url):
    parsed = urlsplit(url)
    if (parsed.scheme != "https" or not parsed.hostname or
            parsed.username is not None or parsed.password is not None or
            any(char.isspace() for char in url)):
        raise DownloadError("invalid HTTPS URL")
    return url


def curl_request(url, destination, token=None):
    # No redirect following: the authenticated API request and the signed
    # storage download are separate calls. Never send the token to storage.
    args = [
        "curl", "--disable", "--globoff", "--silent", "--show-error", "--proto", "=https",
        "--connect-timeout", "5", "--max-time", "15",
        "--max-filesize", str(MAX_ZIP_BYTES), "--output", str(destination),
        "--write-out", "%{http_code}\n%{redirect_url}", "--url", https_url(url),
    ]
    headers = None
    if token is not None:
        if not token or "\r" in token or "\n" in token:
            raise DownloadError("invalid API authentication")
        args.extend(["--header", "@-"])
        headers = ("Accept: application/vnd.github+json\n"
                   "X-GitHub-Api-Version: 2022-11-28\n"
                   f"Authorization: Bearer {token}\n")
    try:
        result = subprocess.run(
            args, input=headers, capture_output=True, text=True,
            timeout=20, check=False,
        )
    except subprocess.TimeoutExpired:
        raise Retryable("curl process timeout") from None
    # Neither stderr nor the redirect URL may be logged: they could contain
    # signed credentials. Only expose fixed messages and status/exit codes.
    if result.returncode in RETRY_CURL:
        raise Retryable(f"curl exit={result.returncode}")
    if result.returncode != 0:
        raise DownloadError(f"curl exit={result.returncode}")
    status_text, _, location = result.stdout.partition("\n")
    if not re.fullmatch(r"[0-9]{3}", status_text):
        raise DownloadError("invalid HTTP status")
    status = int(status_text)
    if status in RETRY_HTTP:
        raise Retryable(f"HTTP {status}")
    return status, location.strip()


def download_zip(api_url, token, archive, request=curl_request, sleep=time.sleep):
    for attempt in range(1, ATTEMPTS + 1):
        try:
            # Discard any partial bytes from an earlier failed attempt.
            archive.unlink(missing_ok=True)
            status, location = request(api_url, os.devnull, token)
            if status != 302:
                raise DownloadError(f"artifact API returned HTTP {status}, expected 302")
            status, _ = request(https_url(location), archive)
            if status != 200:
                raise DownloadError(f"artifact storage returned HTTP {status}, expected 200")
        except Retryable as error:
            print(f"[RETRY] attempt={attempt}/{ATTEMPTS} {error}", flush=True)
            if attempt == ATTEMPTS:
                raise DownloadError("artifact download retry budget exhausted") from None
            sleep(RETRY_DELAY)
        else:
            print(f"[PASS] downloaded exact artifact attempt={attempt}", flush=True)
            return


def verify_and_extract(archive, expected_digest, destination, binary):
    if not re.fullmatch(r"[0-9a-fA-F]{64}", expected_digest):
        raise DownloadError("invalid upload digest")
    size = archive.stat().st_size
    if size == 0 or size > MAX_ZIP_BYTES:
        raise DownloadError("invalid ZIP size")
    digest = hashlib.sha256()
    with archive.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    actual_digest = digest.hexdigest()
    if actual_digest != expected_digest.lower():
        raise DownloadError("ZIP SHA-256 differs from upload digest")
    print(f"[PASS] ZIP SHA-256={actual_digest} bytes={size}", flush=True)

    if binary not in {"lanlink", "lanlink.exe"}:
        raise DownloadError("unexpected binary name")
    daemon = binary.replace("lanlink", "lanlink-daemon", 1)
    expected = {
        f"debug/{binary}", f"release/{binary}",
        f"debug/{daemon}", f"release/{daemon}",
        "debug/daemon-build-info.txt", "release/daemon-build-info.txt",
        "debug/build-info.txt", "release/build-info.txt",
        "BUILD-MANIFEST.txt", "SHA256SUMS", "LICENSE",
    }
    with zipfile.ZipFile(archive) as bundle:
        entries = bundle.infolist()
        files = [entry for entry in entries if not entry.is_dir()]
        if (len(files) != len(expected) or
                {entry.filename for entry in files} != expected or
                any(entry.filename not in {"debug/", "release/"}
                    for entry in entries if entry.is_dir()) or
                sum(entry.file_size for entry in files) > MAX_ZIP_BYTES):
            raise DownloadError("unexpected ZIP contents")
        # Exact allowlist, no extractall/path traversal or existing output.
        destination.mkdir(exist_ok=False)
        for entry in files:
            output = destination / entry.filename
            output.parent.mkdir(parents=True, exist_ok=True)
            with output.open("xb") as stream:
                stream.write(bundle.read(entry))
    print("[PASS] extracted exact artifact file set", flush=True)


def main():
    started = time.monotonic()
    print(f"[START] {datetime.now(timezone.utc).isoformat()}", flush=True)
    rc = 1
    try:
        artifact_id = os.environ["ARTIFACT_ID"]
        digest = os.environ["ARTIFACT_DIGEST"]
        repo = os.environ["GITHUB_REPOSITORY"]
        token = os.environ["GH_TOKEN"]
        api = os.environ["GITHUB_API_URL"].rstrip("/")
        if not re.fullmatch(r"[1-9][0-9]*", artifact_id):
            raise DownloadError("missing or invalid upload artifact ID")
        if not re.fullmatch(r"[0-9a-fA-F]{64}", digest):
            raise DownloadError("missing or invalid upload artifact digest")
        if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo):
            raise DownloadError("invalid repository")
        if api != "https://api.github.com":
            raise DownloadError("unexpected GitHub API origin")
        url = f"{api}/repos/{repo}/actions/artifacts/{artifact_id}/zip"
        binary = "lanlink.exe" if os.environ["RUNNER_OS"] == "Windows" else "lanlink"
        print(f"[INFO] artifact_id={artifact_id}", flush=True)
        with tempfile.TemporaryDirectory() as temp:
            archive = Path(temp) / "artifact.zip"
            download_zip(url, token, archive)
            verify_and_extract(archive, digest, Path("ci-download"), binary)
        rc = 0
    except DownloadError as error:
        print(f"[FAIL] {error}", flush=True)
    except (OSError, KeyError, ValueError, zipfile.BadZipFile):
        # Avoid printing arbitrary URLs, headers, filesystem paths or tokens.
        print("[FAIL] unexpected artifact IO or configuration error", flush=True)
    finally:
        print(f"[END] {datetime.now(timezone.utc).isoformat()} "
              f"elapsed={time.monotonic() - started:.3f}s exit={rc}", flush=True)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
