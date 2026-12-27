"""Desktop companion archive for P03. Product schema 2 remains unchanged."""
import hashlib
import io
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS / "ci"))
import download_artifact as transport

WINDOWS = os.name == "nt"
TARGET = "x86_64-pc-windows-msvc" if WINDOWS else "x86_64-unknown-linux-gnu"
BINARY = "lanlink-desktop.exe" if WINDOWS else "lanlink-desktop"
INFO = "build-info.txt"
MANIFEST = "DESKTOP-MANIFEST.txt"
FILES = (BINARY, INFO, MANIFEST, "LICENSE")
LIMIT = transport.MAX_ZIP_BYTES


def require(condition):
    if not condition:
        raise ValueError("Desktop archive verification failed")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def manifest(commit, run, attempt, event, tag, version):
    require(re.fullmatch("[0-9a-f]{40}", commit))
    require(all(re.fullmatch("[1-9][0-9]*", n) for n in (run, attempt)))
    require(event in {"pull_request", "push", "workflow_dispatch"})
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+[-+.a-zA-Z0-9]*", version))
    require(tag and len(tag.splitlines()) == 1 and tag == tag.strip())
    return (f"desktop_schema=1\ngit_commit={commit}\nrun_id={run}\nrun_attempt={attempt}\n"
            f"event={event}\ngit_tag={tag}\nversion={version}\ntarget={TARGET}\nprofile=release\n"
            "build_command=cargo build --manifest-path apps/desktop/Cargo.toml --release --locked\n"
            ).encode()


def identity(commit, tag, version):
    return (f"product=lanlink-desktop\nversion={version}\ngit_commit={commit}\ngit_tag={tag}\n"
            f"target={TARGET}\nprofile=release\n").encode()


def checksums(files):
    return "".join(f"{sha(files[name])}  {name}\n" for name in FILES).encode()


def unpack(data, digest, expected, info, destination):
    require(0 < len(data) <= LIMIT and sha(data) == digest)
    with zipfile.ZipFile(io.BytesIO(data)) as bundle:
        items = bundle.infolist()
        require(len(items) == len(FILES) + 1)
        require({e.filename for e in items} == set(FILES) | {"SHA256SUMS"})
        require(all(e.orig_filename == e.filename for e in items))
        require(sum(e.file_size for e in items) <= LIMIT)
        files = {e.filename: bundle.read(e) for e in items}
    require(files[MANIFEST] == expected and files[INFO] == info)
    require(files[BINARY] and files["LICENSE"] and files["SHA256SUMS"] == checksums(files))
    destination.mkdir(mode=0o700)
    binary = destination / BINARY
    with binary.open("xb") as out:
        out.write(files[BINARY])
    if not WINDOWS:
        binary.chmod(0o700)
    return binary


def inspect(binary, info):
    env = {k: v for k, v in os.environ.items() if not k.startswith("LANLINK_") and k != "GH_TOKEN"}
    env["LANLINK_LOG_LEVEL"] = "OFF"
    result = subprocess.run([str(binary.resolve()), "--build-info"], env=env,
                            stdin=subprocess.DEVNULL, capture_output=True, timeout=10)
    require(result.returncode == 0 and not result.stderr and result.stdout == info)


def ci(mode):
    env = os.environ
    commit = env["GITHUB_SHA"]
    tag = env["LANLINK_BUILD_TAG"]
    version = env["DESKTOP_VERSION"]
    expected = manifest(commit, env["GITHUB_RUN_ID"], env["GITHUB_RUN_ATTEMPT"],
                        env["GITHUB_EVENT_NAME"], tag, version)
    info = identity(commit, tag, version)
    if mode == "stage":
        folder = Path("desktop-artifacts")
        folder.mkdir()
        binary = folder / BINARY
        shutil.copy(Path("apps/desktop/target/release") / BINARY, binary)
        inspect(binary, info)
        (folder / INFO).write_bytes(info)
        (folder / MANIFEST).write_bytes(expected)
        shutil.copyfile("LICENSE", folder / "LICENSE")
        (folder / "SHA256SUMS").write_bytes(checksums({k: (folder / k).read_bytes() for k in FILES}))
        return
    require(mode == "verify")
    artifact = env["ARTIFACT_ID"]
    digest = env["ARTIFACT_DIGEST"]
    require(re.fullmatch("[1-9][0-9]*", artifact) and re.fullmatch("[a-f0-9]{64}", digest))
    repo = env["GITHUB_REPOSITORY"]
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo))
    url = f"https://api.github.com/repos/{repo}/actions/artifacts/{artifact}/zip"
    with tempfile.TemporaryDirectory() as folder:
        archive = Path(folder) / "archive.zip"
        transport.download_zip(url, env.pop("GH_TOKEN"), archive)
        require(0 < archive.stat().st_size <= LIMIT)
        binary = unpack(archive.read_bytes(), digest, expected, info, Path(folder) / "checked")
        inspect(binary, info)
    print(f"[PASS] Desktop download id={artifact} sha256={digest} commit={commit} "
          f"target={TARGET} version={version} attempt={env['GITHUB_RUN_ATTEMPT']}", flush=True)


if __name__ == "__main__":
    try:
        ci(sys.argv[1])
    except (OSError, ValueError, KeyError, zipfile.BadZipFile, subprocess.SubprocessError,
            transport.DownloadError):
        sys.exit("[FAIL] Desktop companion archive")
