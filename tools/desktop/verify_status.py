"""Dedicated CI user only: actual desktop worker and foreground daemon."""
import json
import os
import sys
from pathlib import Path
import subprocess
import tempfile
import time
from datetime import datetime, timezone

SUFFIX = ".exe" if os.name == "nt" else ""
ROOT = Path("target/release").resolve()
CLI = ROOT / ("lanlink" + SUFFIX)
DAEMON = ROOT / ("lanlink-daemon" + SUFFIX)
DESKTOP = Path("apps/desktop/target/release").resolve() / ("lanlink-desktop" + SUFFIX)


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def invoke(args, env, code, stdout="", stderr="", timeout=22):
    result = subprocess.run(args, env=env, stdin=subprocess.DEVNULL,
                            capture_output=True, text=True, encoding="utf-8", timeout=timeout)
    require(result.returncode == code, f"unexpected exit={result.returncode}")
    require(result.stdout == stdout, "unexpected stdout")
    require(result.stderr == stderr, "unexpected stderr")


def cycle(root, env):
    # Refuse to operate on an existing or unknown daemon.
    invoke([str(CLI), "status"], env, 3, stderr="Error: NOT_RUNNING\n")
    invoke([str(DESKTOP), "--status-probe"], env, 3, "NOT_RUNNING\n")
    invoke([str(DESKTOP), "--devices-probe"], env, 3, "NOT_RUNNING\n", timeout=35)
    ready = root / "ready.txt"
    errors = root / "daemon-stderr.txt"
    with ready.open("wb") as out, errors.open("wb") as err:
        proc = subprocess.Popen([str(DAEMON), "--foreground"], env=env,
                                stdin=subprocess.DEVNULL, stdout=out, stderr=err)
        try:
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                require(proc.poll() is None, "daemon exited before readiness")
                if ready.read_bytes().strip() == b"READY":
                    break
                time.sleep(0.02)
            else:
                raise AssertionError("daemon readiness timed out")
            for _ in range(2):
                invoke([str(DESKTOP), "--status-probe"], env, 0, "RUNNING\n")
                invoke([str(DESKTOP), "--devices-probe"], env, 0, "DISABLED\n", timeout=35)
                require(proc.poll() is None, "desktop query stopped daemon")
            if os.name != "nt":
                invoke(["timeout", "30s", "xvfb-run", "-a", str(DESKTOP), "--window-smoke"],
                       env, 0, "[PASS] desktop native window and real status, subscription and devices queries\n",
                       timeout=35)
                require(proc.poll() is None, "closing desktop stopped daemon")
            invoke([str(CLI), "status"], env, 0, "running\n")
            invoke([str(CLI), "stop"], env, 0, "stopped\n")
            require(proc.wait(timeout=10) == 0, "daemon exit failed")
            invoke([str(DESKTOP), "--status-probe"], env, 3, "NOT_RUNNING\n")
            invoke([str(DESKTOP), "--devices-probe"], env, 3, "NOT_RUNNING\n", timeout=35)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=10)
    require(errors.read_bytes() == b"", "daemon stderr not empty")
    logs = "".join(p.read_text(encoding="utf-8") for p in root.glob("lanlink-desktop-*.log"))
    count = 5 if os.name != "nt" else 4
    require(logs.count("event=status_checked") == count, "desktop status log count mismatch")
    require(logs.count("event=devices_checked") == count, "desktop devices log count mismatch")
    require("role=desktop" in logs, "desktop role missing")
    require(str(root) not in logs, "log path leaked")
    print("[PASS] absent, running, repeat query, own daemon normal exit, absent, desktop logs", flush=True)
    print("[PASS] real users IPC: absent, discovery disabled, repeat, absent; device logs", flush=True)
    if os.name != "nt":
        print("[PASS] actual Linux window and independent daemon lifecycle", flush=True)


def watch_cycle(root, env, mode):
    # Separate from the manual query log-count checks. No LAN or fixture source.
    invoke([str(CLI), "status"], env, 3, stderr="Error: NOT_RUNNING\n")
    prefix = mode[2:]
    output = root / f"{prefix}-stdout.txt"
    errors = root / f"{prefix}-stderr.txt"
    before = "".join(p.read_text(encoding="utf-8") for p in root.glob("lanlink-desktop-*.log"))

    def wait_phase(expected):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            lines = output.read_bytes().rpartition(b"\n")[0].splitlines()
            if lines == expected:
                return
            require(lines == expected[:len(lines)], "unexpected subscription probe phase")
            require(watch.poll() is None, "subscription probe exited too early")
            time.sleep(0.02)
        raise AssertionError("subscription probe phase timed out")

    def daemon_cycle(index, expected):
        ready = root / f"{prefix}-daemon-{index}-ready.txt"
        errfile = root / f"{prefix}-daemon-{index}-stderr.txt"
        with ready.open("wb") as out, errfile.open("wb") as err:
            proc = subprocess.Popen([str(DAEMON), "--foreground"], env=env,
                                    stdin=subprocess.DEVNULL, stdout=out, stderr=err)
            try:
                deadline = time.monotonic() + 10
                while time.monotonic() < deadline:
                    require(proc.poll() is None, "watch daemon exited before readiness")
                    if ready.read_bytes().strip() == b"READY":
                        break
                    time.sleep(0.02)
                else:
                    raise AssertionError("watch daemon readiness timed out")
                wait_phase(expected)
                if index == 2:
                    require(watch.wait(timeout=10) == 0, "subscription probe exit failed")
                require(proc.poll() is None, "watch unexpectedly stopped daemon")
                invoke([str(CLI), "status"], env, 0, "running\n")
                invoke([str(CLI), "stop"], env, 0, "stopped\n")
                require(proc.wait(timeout=10) == 0, "watch daemon exit failed")
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=10)
        require(errfile.read_bytes() == b"", "watch daemon stderr not empty")

    with output.open("wb") as out, errors.open("wb") as err:
        watch = subprocess.Popen([str(DESKTOP), mode], env=env,
                                 stdin=subprocess.DEVNULL, stdout=out, stderr=err)
        try:
            wait_phase([b"ABSENT"])
            daemon_cycle(1, [b"ABSENT", b"CONNECTED"])
            wait_phase([b"ABSENT", b"CONNECTED", b"LOST"])
            daemon_cycle(2, [b"ABSENT", b"CONNECTED", b"LOST", b"RECONNECTED"])
        finally:
            if watch.poll() is None:
                watch.kill()
                watch.wait(timeout=10)
    require(errors.read_bytes() == b"", "subscription probe stderr not empty")
    logs = "".join(p.read_text(encoding="utf-8") for p in root.glob("lanlink-desktop-*.log"))
    require(logs.count("event=subscription_changed") - before.count("event=subscription_changed") >= 4,
            "watch transition logs missing")
    if mode == "--live-probe":
        require(logs.count("event=devices_checked") - before.count("event=devices_checked") == 2,
                "expected a fresh device query after both connections")
    require(str(root) not in logs, "log path leaked")
    print(f"[PASS] {prefix}: absent, connect, daemon exit, reconnect; independent daemon", flush=True)


def test_binary(name, *selection):
    # Resolve only the artifact built by this Cargo invocation, never a stale glob.
    result = subprocess.run(
        ["cargo", "test", "--locked", "--no-run", "--message-format=json",
         "--bin", name, *selection],
        stdout=subprocess.PIPE, text=True, check=True, timeout=180,
    )
    artifacts = [json.loads(line) for line in result.stdout.splitlines()]
    paths = [item["executable"] for item in artifacts
             if item["reason"] == "compiler-artifact" and item["target"]["name"] == name
             and item["profile"]["test"] and item["executable"]]
    require(len(paths) == 1, "expected exactly one test binary for " + name)
    return Path(paths[0]).resolve(strict=True)


def private_receive():
    desktop = test_binary("lanlink-desktop", "--manifest-path", "apps/desktop/Cargo.toml")
    daemon = test_binary("lanlink-daemon", "-p", "lanlink-daemon")
    env = {k: v for k, v in os.environ.items() if not k.startswith("LANLINK_")}
    refused = subprocess.run(
        [desktop, "--ignored", "--exact", "inbox::tests::private_receive::receive_and_revoke"],
        env=env, capture_output=True, text=True, timeout=10,
    )
    require(refused.returncode != 0 and "private Desktop fixture required" in refused.stdout
            and "0 passed; 1 failed" in refused.stdout, "missing isolation refusal")
    print("[PASS] C1b2 direct Desktop fixture refused before IPC", flush=True)
    subprocess.run(
        [sys.executable, "tools/p02-04/verify-linux-isolation.py",
         "--candidate-test", daemon, "--desktop-test", desktop],
        env=env, check=True, timeout=80,
    )

    subprocess.run(
        [sys.executable, "tools/p02-04/verify-linux-isolation.py",
         "--candidate-test", daemon, "--cli-test", CLI.resolve(strict=True)],
        env=env, check=True, timeout=80,
    )

    subprocess.run(
        [sys.executable, "tools/p02-04/verify-linux-isolation.py",
         "--candidate-test", DAEMON.resolve(strict=True), "--foreground-cli", CLI.resolve(strict=True)],
        env=env, check=True, timeout=80,
    )


def main():
    start = time.monotonic()
    code = 1
    print(f"[START] {datetime.now(timezone.utc).isoformat()}", flush=True)
    try:
        with tempfile.TemporaryDirectory(prefix="lanlink-desktop-status-") as path:
            root = Path(path).resolve()
            env = os.environ.copy()
            for key in ("LANLINK_LOG_MAX_FILE_BYTES", "LANLINK_LOG_MAX_TOTAL_BYTES",
                        "LANLINK_LOG_RETENTION_DAYS", "LANLINK_TEST_FIXTURE_EVENTS"):
                env.pop(key, None)
            env.update(LANLINK_LOG_DIR=str(root), LANLINK_LOG_LEVEL="INFO",
                       LIBGL_ALWAYS_SOFTWARE="1")
            cycle(root, env)
            watch_cycle(root, env, "--watch-probe")
            watch_cycle(root, env, "--live-probe")
        if sys.platform == "linux":
            private_receive()
            # Temporary PR-only dependency evaluation. The committed manifests,
            # lock files and the required --locked checks remain untouched.
            import shutil
            import re
            with tempfile.TemporaryDirectory(dir="apps", prefix="tray-eval-") as tmp:
                probe = Path(tmp)
                orig = Path("apps/desktop")
                base = (orig / "Cargo.lock").read_text()
                shutil.copy(orig / "Cargo.lock", probe)
                (probe / "src").mkdir()
                (probe / "src/main.rs").write_text("fn main() {}")
                manifest = (orig / "Cargo.toml").read_text()
                info = subprocess.check_output(["cargo", "info", "tray-icon"], text=True, cwd=probe)
                print("TRAY-INFO", info, flush=True)
                version = re.search(r"version: ([0-9.]+)", info).group(1)
                if "ksni" in info:
                    extra = 'tray-icon = { version = "=' + version + '", default-features = false, features = ["ksni"] }'
                else:
                    extra = """[target.'cfg(windows)'.dependencies]
tray-icon = { version = "=%s", default-features = false }
[target.'cfg(target_os = "linux")'.dependencies]
ksni = { version = "0.3", features = ["blocking"] }""" % version
                print("TRAY-EXTRA", json.dumps(extra), flush=True)
                (probe / "Cargo.toml").write_text(manifest + "\n" + extra + "\n")
                subprocess.run(["cargo", "tree", "--depth", "1"], check=True, cwd=probe)
                parts = (probe / "Cargo.lock").read_text().split("[[package]]")
                for n, part in enumerate(parts):
                    if part not in base.split("[[package]]"):
                        print("TRAY-PART", json.dumps([n, part]))
                for n, part in enumerate(base.split("[[package]]")):
                    if part not in parts:
                        print("TRAY-OLD", n)
                print("TRAY-COUNT", len(parts), flush=True)
        code = 0
    finally:
        print(f"[END] {datetime.now(timezone.utc).isoformat()} "
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
