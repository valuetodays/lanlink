"""Dedicated isolated CI account only: actual Release background lifecycle."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from threading import Barrier

ROOT = Path(sys.argv[1] if len(sys.argv) == 2 else "target/release").resolve()
SUFFIX = ".exe" if os.name == "nt" else ""
CLI = ROOT / ("lanlink" + SUFFIX)
RUNNING = '{"ok":true,"state":"running"}\n'
ABSENT = '{"ok":false,"error":"NOT_RUNNING"}\n'


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def invoke(env, args, code, stdout="", stderr="", binary=CLI, cwd=None):
    print(f"[CASE] {args[0]} expected_exit={code}", flush=True)
    result = subprocess.run(
        [str(binary), *args], env=env, cwd=cwd, stdin=subprocess.DEVNULL,
        capture_output=True, text=True, encoding="utf-8", timeout=25,
    )
    require(result.returncode == code, f"{args[0]}: unexpected exit={result.returncode}")
    require(result.stdout == stdout, f"{args[0]}: unexpected stdout")
    require(result.stderr == stderr, f"{args[0]}: unexpected stderr")


def daemon_logs(root):
    return "".join(p.read_text(encoding="utf-8") for p in root.glob("lanlink-daemon-*.log"))


def stopped(root, env, count):
    invoke(env, ["/stop", "--json"], 0, '{"ok":true,"state":"stopped"}\n')
    invoke(env, ["status", "--json"], 3, stderr=ABSENT)
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        if daemon_logs(root).count("event=stopped") == count:
            return
        time.sleep(0.05)
    raise AssertionError("normal daemon stop log missing")


def concurrent_start(env, command, barrier):
    barrier.wait(timeout=5)
    invoke(env, [command, "--json"], 0, RUNNING)


def main():
    start = time.monotonic()
    code = 1
    print(f"[START] {datetime.now(timezone.utc).isoformat()}", flush=True)
    try:
        with tempfile.TemporaryDirectory(prefix="lanlink-cli-start-") as path:
            root = Path(path)
            env = os.environ.copy()
            for key in ("LANLINK_LOG_MAX_FILE_BYTES", "LANLINK_LOG_MAX_TOTAL_BYTES",
                        "LANLINK_LOG_RETENTION_DAYS"):
                env.pop(key, None)
            env.update(LANLINK_LOG_DIR=str(root), LANLINK_LOG_LEVEL="INFO")
            # Never operate on an existing/unknown service.
            invoke(env, ["status", "--json"], 3, stderr=ABSENT)
            isolated = root / "isolated binaries"
            isolated.mkdir()
            copied_cli = isolated / CLI.name
            shutil.copy2(CLI, copied_cli)
            try:
                # Both cwd and PATH contain the real daemon, but the sibling
                # is missing. The command must fail instead of searching.
                fallback_env = dict(env, PATH=str(ROOT) + os.pathsep + env.get("PATH", ""))
                invoke(fallback_env, ["start", "--json"], 1,
                       stderr='{"ok":false,"error":"INTERNAL"}\n', binary=copied_cli, cwd=ROOT)
                invoke(env, ["status", "--json"], 3, stderr=ABSENT)
                # A real executable that exits without serving IPC is not ready.
                shutil.copy2(CLI, isolated / ("lanlink-daemon" + SUFFIX))
                invoke(env, ["/start"], 1, stderr="Error: INTERNAL\n", binary=copied_cli)
                invoke(env, ["status", "--json"], 3, stderr=ABSENT)
                print("[PASS] missing sibling, no PATH/cwd fallback, exited child is not ready", flush=True)
                invoke(env, ["/start", "private-start-test"], 2,
                       stderr="Error: unsupported command or arguments. See lanlink /help.\n")
                invoke(env, ["/start"], 0, "running\n", cwd=isolated)
                # The launch CLI has exited; an independent process can query.
                invoke(env, ["status", "--json"], 0, RUNNING)
                invoke(env, ["start", "--json"], 0, RUNNING)
                require(daemon_logs(root).count("event=started") == 1, "duplicate daemon")
                stopped(root, env, 1)
                print("[PASS] detached readiness, sibling resolution, aliases, restartable stop", flush=True)
                # Repeat the Linux publication race under synchronized launch.
                # Windows retains the existing single concurrent-start round.
                rounds = 10 if sys.platform.startswith("linux") else 1
                with ThreadPoolExecutor(max_workers=2) as pool:
                    for count in range(2, rounds + 2):
                        barrier = Barrier(2)
                        first = pool.submit(concurrent_start, env, "start", barrier)
                        second = pool.submit(concurrent_start, env, "/start", barrier)
                        first.result(timeout=30)
                        second.result(timeout=30)
                        invoke(env, ["/status"], 0, "running\n")
                        require(daemon_logs(root).count("event=started") == count,
                                "concurrent duplicate")
                        stopped(root, env, count)
                print(f"[PASS] concurrent start/restart rounds={rounds}", flush=True)
                logs = "".join(p.read_text(encoding="utf-8") for p in root.glob("*.log"))
                require("event=command_completed" in logs, "CLI success log missing")
                require("event=command_rejected" in logs, "CLI rejection log missing")
                require("private-start-test" not in logs and str(root) not in logs, "privacy leak")
                print("[PASS] concurrent start, single owner, recovery and file log privacy", flush=True)
            finally:
                # This dedicated CI account was proven absent before the test.
                # Only authenticated IPC cleanup; never search/kill a PID.
                subprocess.run([str(CLI), "stop"], env=env, stdin=subprocess.DEVNULL,
                               capture_output=True, timeout=25)
        code = 0
    finally:
        print(f"[END] {datetime.now(timezone.utc).isoformat()} "
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
