"""Dedicated CI user only: actual desktop worker and foreground daemon."""
import os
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
                       env, 0, "[PASS] desktop native window and real status and devices queries\n",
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
        code = 0
    finally:
        print(f"[END] {datetime.now(timezone.utc).isoformat()} "
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
