"""P01.06 acceptance of a trusted main CI ZIP on an isolated ordinary user account."""
import argparse
import contextlib
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import zipfile

WINDOWS = os.name == "nt"
TARGET = "x86_64-pc-windows-msvc" if WINDOWS else "x86_64-unknown-linux-gnu"
SUFFIX = ".exe" if WINDOWS else ""
CLI = "lanlink" + SUFFIX
DAEMON = "lanlink-daemon" + SUFFIX
BODY = "synthetic-fixture " * 400
MAX_BYTES = 64 * 1024 * 1024
FILES = {"BUILD-MANIFEST.txt", "LICENSE", "SHA256SUMS"}
for profile in ("debug", "release"):
    FILES.update(f"{profile}/{name}" for name in
                 (CLI, DAEMON, "build-info.txt", "daemon-build-info.txt"))


class Failure(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Failure(message)


def report(message):
    print(message, flush=True)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def extract(archive, digest, destination):
    require(0 < archive.stat().st_size <= MAX_BYTES, "ZIP size")
    require(re.fullmatch(r"[0-9a-f]{64}", digest) is not None, "ZIP digest syntax")
    # Verify and extract the same in-memory bytes; never extract arbitrary paths.
    data = archive.read_bytes()
    require(sha(data) == digest, "ZIP SHA256 mismatch")
    import io
    with zipfile.ZipFile(io.BytesIO(data)) as bundle:
        entries = bundle.infolist()
        files = [entry for entry in entries if not entry.is_dir()]
        require(len(files) == len(FILES) and {e.filename for e in files} == FILES,
                "unexpected ZIP file set")
        require(all(e.filename in {"debug/", "release/"} for e in entries if e.is_dir()),
                "unexpected ZIP directory")
        require(sum(e.file_size for e in files) <= MAX_BYTES, "ZIP expanded size")
        for entry in files:
            path = destination / entry.filename
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(bundle.read(entry))
    report("[PASS] trusted ZIP digest and exact eleven-file archive")


def checksums(root):
    seen = set()
    for line in (root / "SHA256SUMS").read_text(encoding="utf-8").splitlines():
        match = re.fullmatch(r"([0-9a-f]{64}) [ *]([a-zA-Z0-9_./-]+)", line)
        require(match is not None, "invalid checksum line")
        digest, name = match.groups()
        require(name in FILES - {"SHA256SUMS"} and name not in seen, "checksum file set")
        path = root / name
        require(path.is_file() and not path.is_symlink(), "missing/linked artifact file")
        require(path.stat().st_size <= MAX_BYTES, "artifact file size")
        require(sha(path.read_bytes()) == digest, "checksum mismatch: " + name)
        seen.add(name)
    require(seen == FILES - {"SHA256SUMS"}, "missing checksum")
    report("[PASS] ten inner SHA256 checksums")


def metadata(data):
    result = {}
    for line in data.decode("utf-8").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            require(key not in result, "duplicate metadata key")
            result[key] = value
    return result


def invoke(binary, env, args, expected=0):
    result = subprocess.run([str(binary), *args], env=env, stdin=subprocess.DEVNULL,
                            capture_output=True, timeout=25)
    require(result.returncode == expected,
            f"{args[0]} expected_exit={expected} actual_exit={result.returncode}")
    require(not (result.stderr if expected == 0 else result.stdout), "stdout/stderr separation")
    return result.stdout if expected == 0 else result.stderr


def error(binary, env, args, code, name):
    require(json.loads(invoke(binary, env, args, code)) == {"ok": False, "error": name},
            "unexpected error contract: " + name)


def provenance(root, env, commit, run_id, event):
    manifest = metadata((root / "BUILD-MANIFEST.txt").read_bytes())
    for key, value in {"artifact_schema": "2", "git_commit": commit, "target": TARGET,
                       "run_id": run_id, "event": event, "git_tag": "none"}.items():
        require(manifest.get(key) == value, "manifest mismatch: " + key)
    for profile in ("debug", "release"):
        for name, product, option, info, size_key in [
            (CLI, "lanlink", "/buildinfo", "build-info.txt", profile + "_size_bytes"),
            (DAEMON, "lanlink-daemon", "--build-info", "daemon-build-info.txt",
             profile + "_daemon_size_bytes"),
        ]:
            binary = root / profile / name
            require(str(binary.stat().st_size) == manifest.get(size_key), "binary size mismatch")
            if not WINDOWS:
                binary.chmod(0o700)
            output = invoke(binary, dict(env, LANLINK_LOG_LEVEL="OFF"), [option])
            require(output == (root / profile / info).read_bytes(), "build info bytes mismatch")
            require(metadata(output) == {
                "product": product, "version": manifest["version"], "git_commit": commit,
                "git_tag": "none", "target": TARGET, "profile": profile,
            }, "binary identity mismatch")
    report("[PASS] all four binary identities, manifest, target and commit")


def environment(logs):
    env = os.environ.copy()
    for key in ("LANLINK_TEST_FIXTURE_EVENTS", "LANLINK_LOG_MAX_FILE_BYTES",
                "LANLINK_LOG_MAX_TOTAL_BYTES", "LANLINK_LOG_RETENTION_DAYS"):
        env.pop(key, None)
    env.update(LANLINK_LOG_DIR=str(logs), LANLINK_LOG_LEVEL="INFO", MSYS2_ARG_CONV_EXCL="*")
    return env


def status(cli, env):
    require(json.loads(invoke(cli, env, ["status", "--json"])) ==
            {"ok": True, "state": "running"}, "status mismatch")


def absent(cli, env):
    error(cli, env, ["status", "--json"], 3, "NOT_RUNNING")


def stop(cli, env):
    require(json.loads(invoke(cli, env, ["stop", "--json"])) ==
            {"ok": True, "state": "stopped"}, "stop mismatch")


def log_text(logs, pattern="*.log"):
    return "".join(path.read_text(encoding="utf-8") for path in logs.glob(pattern))


@contextlib.contextmanager
def owned_child(binary, env, args, folder, name, console=False):
    out, err = folder / (name + ".out"), folder / (name + ".err")
    with out.open("wb") as stdout, err.open("wb") as stderr:
        flags = subprocess.CREATE_NEW_CONSOLE if WINDOWS and console else 0
        child = subprocess.Popen([str(binary), *args], env=env, stdin=subprocess.DEVNULL,
                                 stdout=stdout, stderr=stderr, creationflags=flags,
                                 start_new_session=not WINDOWS)
        try:
            yield child, out, err
        finally:
            if child.poll() is None:
                # Only a Popen handle returned by this invocation, never a discovered PID.
                child.kill()
                child.wait(timeout=10)


def ready(child, out):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        require(child.poll() is None, "owned daemon exited before READY")
        if out.read_bytes().strip() == b"READY":
            return
        time.sleep(0.02)
    raise Failure("owned daemon readiness timeout")


def interrupt(child):
    if WINDOWS:
        # Private console, no signalling the caller or daemon.
        code = """import ctypes, sys, time
k = ctypes.WinDLL("kernel32", use_last_error=True)
k.FreeConsole()
if not k.AttachConsole(int(sys.argv[1])): sys.exit(1)
if not k.SetConsoleCtrlHandler(None, 1): sys.exit(2)
if not k.GenerateConsoleCtrlEvent(0, 0): sys.exit(3)
time.sleep(0.2)
"""
        result = subprocess.run([sys.executable, "-c", code, str(child.pid)],
                                creationflags=subprocess.CREATE_NO_WINDOW,
                                capture_output=True, timeout=10)
        require(result.returncode == 0, "private Ctrl+C delivery")
    else:
        child.send_signal(signal.SIGINT)


def events(child, path, count=3):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        require(child.poll() is None, "listener exited")
        values = [json.loads(line) for line in path.read_bytes().split(b"\n")[:-1]]
        if len(values) >= count:
            ids = [int(item["event_id"][2:]) for item in values]
            require(ids == sorted(set(ids)), "event order")
            require(len({item["subscription_id"] for item in values}) == 1, "subscription ID")
            require(all(item["type"] == "fixture.message" and item["data"] == {"text": BODY}
                        for item in values), "fixture event content")
            return values
        time.sleep(0.025)
    raise Failure("listener event deadline")


def listener_exit(child, err, code, name):
    require(child.wait(timeout=10) == code, "listener exit: " + name)
    require(json.loads(err.read_bytes()) == {"ok": False, "error": name}, "listener error: " + name)


def background(cli, folder):
    folder.mkdir()
    env = environment(folder)
    absent(cli, env)
    # Isolated account precondition: no other process may start/stop LanLink.
    # Only clean up if the new daemon actually wrote its startup marker here.
    try:
        require(invoke(cli, env, ["/start"]).strip() == b"running", "background start")
        status(cli, env)
        require(json.loads(invoke(cli, env, ["start", "--json"])) ==
                {"ok": True, "state": "running"}, "duplicate start")
        require(log_text(folder, "lanlink-daemon-*.log").count("event=started") == 1,
                "background ownership marker")
        error(cli, env, ["/receive", "/timeout:1", "--json"], 5, "TIMEOUT")
        status(cli, env)
        stop(cli, env)
        absent(cli, env)
    finally:
        if log_text(folder, "lanlink-daemon-*.log").count("event=started") == 1:
            # If assertion failed before normal stop, stop only the proven test instance.
            result = subprocess.run([str(cli), "status", "--json"], env=env,
                                    capture_output=True, timeout=25)
            if result.returncode == 0:
                stop(cli, env)
                absent(cli, env)
    report("[PASS] background start, duplicate start, idle timeout, stop")


def foreground(cli, daemon, folder):
    folder.mkdir()
    env = environment(folder)
    absent(cli, env)
    env["LANLINK_TEST_FIXTURE_EVENTS"] = "1"
    with owned_child(daemon, env, ["--foreground"], folder, "daemon-first") as (proc, out, _):
        ready(proc, out)
        status(cli, env)
        with owned_child(cli, env, ["/listen", "--jsonl"], folder, "one", True) as (a, ao, ae):
            with owned_child(cli, env, ["listen", "--json"], folder, "two", True) as (b, bo, be):
                events(a, ao)
                two = events(b, bo)
                one = events(a, ao)
                require(one[0]["subscription_id"] != two[0]["subscription_id"], "independent subscriptions")
                require({e["event_id"] for e in one} & {e["event_id"] for e in two}, "broadcast overlap")
                value = json.loads(invoke(cli, env, ["receive", "--timeout", "3", "--json"]))
                require(value["data"] == {"text": BODY}, "JSON receive")
                require(invoke(cli, env, ["/receive", "/timeout:3"]).decode().splitlines() == [BODY],
                        "text receive")
                interrupt(a)
                listener_exit(a, ae, 130, "CANCELLED")
                status(cli, env)
                before = len(events(b, bo))
                events(b, bo, before + 1)
                proc.kill()
                require(proc.wait(timeout=10) != 0, "forced exit")
                listener_exit(b, be, 12, "DISCONNECTED")
    absent(cli, env)
    with owned_child(daemon, env, ["--foreground"], folder, "daemon-recovered") as (proc, out, _):
        ready(proc, out)
        status(cli, env)
        require(json.loads(invoke(cli, env, ["receive", "--timeout", "3", "--json"]))["data"] ==
                {"text": BODY}, "receive after restart")
        stop(cli, env)
        require(proc.wait(timeout=10) == 0, "graceful stop")
    absent(cli, env)
    report("[PASS] two CLI listeners, text/JSON/JSONL, Ctrl+C, continued delivery, forced exit and restart")


def verify(args):
    require(platform.machine().lower() in {"amd64", "x86_64"}, "x64 required")
    require(WINDOWS or sys.platform.startswith("linux"), "Windows or Linux required")
    require(args.isolated_account, "isolated account confirmation required")
    require(re.fullmatch(r"[0-9a-f]{40}", args.commit) is not None, "commit syntax")
    require(re.fullmatch(r"[1-9][0-9]*", args.run_id) is not None, "run ID syntax")
    report("expected_commit=" + args.commit)
    report("run_id=" + args.run_id)
    report("target=" + TARGET)
    report("os=" + platform.system() + " " + platform.release() + " " + platform.version())
    if not WINDOWS:
        report("libc=" + " ".join(platform.libc_ver()))
        if Path("/etc/os-release").is_file():
            for line in Path("/etc/os-release").read_text(encoding="utf-8").splitlines():
                if line.startswith("PRETTY_NAME="):
                    report(line)
    for tool in ("rustc", "cargo"):
        report(tool + ("=present-on-PATH" if shutil.which(tool) else "=not-on-PATH"))
    report("python=" + platform.python_version())
    with tempfile.TemporaryDirectory(prefix="lanlink-p01-06-") as tmp:
        folder = Path(tmp)
        binary_root = folder / "artifact"
        binary_root.mkdir()
        event = "push"
        if args.ci_extracted:
            require(os.environ.get("GITHUB_ACTIONS") == "true" and
                    os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted", "CI input only")
            event = os.environ["GITHUB_EVENT_NAME"]
            require(args.commit == os.environ["GITHUB_SHA"] and
                    args.run_id == os.environ["GITHUB_RUN_ID"], "CI checkout")
            for name in FILES:
                source = args.artifact / name
                require(source.is_file() and not source.is_symlink(), "missing CI artifact")
                require(source.stat().st_size <= MAX_BYTES, "CI artifact size")
                destination = binary_root / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, destination)
            report("[INFO] CI-only extracted input; ZIP digest verified by preceding CI gate")
        else:
            extract(args.artifact, args.sha256 or "", binary_root)
        checksums(binary_root)
        logs = folder / "preflight"
        logs.mkdir()
        env = environment(logs)
        provenance(binary_root, env, args.commit, args.run_id, event)
        cli, daemon = binary_root / "release" / CLI, binary_root / "release" / DAEMON
        absent(cli, env)
        report("[PASS] no existing daemon; no unknown service modified")
        require(b"Usage: lanlink" in invoke(cli, env, ["/help"]), "help")
        require(invoke(cli, env, ["/version"]).strip() == b"lanlink 0.1.0-dev", "version")
        error(cli, env, ["receive", "--timeout", "1", "--json"], 3, "NOT_RUNNING")
        invoke(cli, env, ["receive", "--timeout", "0"], 2)
        background(cli, folder / "background")
        foreground(cli, daemon, folder / "foreground")
        all_logs = "".join(p.read_text(encoding="utf-8") for p in folder.rglob("*.log"))
        require("event=command_completed" in all_logs and "event=command_rejected" in all_logs,
                "CLI logs")
        require("event=started" in all_logs and "event=stopped" in all_logs, "daemon logs")
        require(BODY.strip() not in all_logs and "synthetic-fixture" not in all_logs and
                str(folder) not in all_logs, "log privacy")
        report("[PASS] file logs and synthetic body privacy")
        absent(cli, env)
    report("[PASS] P01.06 automated scenarios")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--sha256")
    parser.add_argument("--isolated-account", action="store_true")
    parser.add_argument("--ci-extracted", action="store_true")
    args = parser.parse_args()
    start = time.monotonic()
    report("[START] " + datetime.now(timezone.utc).isoformat())
    rc = 1
    try:
        verify(args)
        rc = 0
    except Failure as exc:
        report("[FAIL] " + str(exc))
    except (OSError, ValueError, KeyError, zipfile.BadZipFile, subprocess.SubprocessError) as exc:
        report("[FAIL] " + type(exc).__name__ + " (sensitive paths/output omitted)")
    except KeyboardInterrupt:
        report("[FAIL] interrupted")
    finally:
        report(f"[END] {datetime.now(timezone.utc).isoformat()} elapsed={time.monotonic()-start:.3f}s exit={rc}")
    return rc


if __name__ == "__main__":
    sys.exit(main())
