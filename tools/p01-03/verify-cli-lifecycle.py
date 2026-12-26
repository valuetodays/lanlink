"""Dedicated CI user only: actual Release CLI and daemon (canonical endpoint)."""
import os
from pathlib import Path
import subprocess
import tempfile
import time
from datetime import datetime, timezone

ROOT = Path("target/release").resolve()
SUFFIX = ".exe" if os.name == "nt" else ""
CLI = ROOT / ("lanlink" + SUFFIX)
DAEMON = ROOT / ("lanlink-daemon" + SUFFIX)


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def invoke(env, args, code, stdout="", stderr=""):
    result = subprocess.run(
        [str(CLI), *args], env=env, stdin=subprocess.DEVNULL,
        capture_output=True, text=True, encoding="utf-8", timeout=22,
    )
    require(result.returncode == code, f"{args[0]}: unexpected exit={result.returncode}")
    require(result.stdout == stdout, f"{args[0]}: unexpected stdout")
    require(result.stderr == stderr, f"{args[0]}: unexpected stderr")


def cycle(root, env, json_stop):
    ready = root / "ready.txt"
    errors = root / "daemon-stderr.txt"
    with ready.open("wb") as out, errors.open("wb") as err:
        proc = subprocess.Popen(
            [str(DAEMON), "--foreground"], env=env, stdin=subprocess.DEVNULL,
            stdout=out, stderr=err,
        )
        try:
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                require(proc.poll() is None, "daemon exited before readiness")
                if ready.read_bytes().strip() == b"READY":
                    break
                time.sleep(0.02)
            else:
                raise AssertionError("daemon readiness timed out")
            invoke(env, ["status"], 0, "running\n")
            invoke(env, ["/textstatus", "--json"], 0,
                   '{"ok":true,"state":"disabled","session":null}\n')
            for args in (["listentext", "--jsonl"], ["receivetext", "--json"]):
                invoke(env, args, 4, stderr='{"ok":false,"error":"ACCESS_DENIED"}\n')
            invoke(env, ["textstatus"], 0, "Text: disabled\n")
            invoke(env, ["/status", "--json"], 0, '{"ok":true,"state":"running"}\n')
            invoke(env, ["status", "private-test-argument"], 2,
                   stderr="Error: unsupported command or arguments. See lanlink /help.\n")
            require(proc.poll() is None, "status unexpectedly stopped daemon")
            if json_stop:
                invoke(env, ["stop", "--json"], 0, '{"ok":true,"state":"stopped"}\n')
            else:
                invoke(env, ["/stop"], 0, "stopped\n")
            require(proc.wait(timeout=10) == 0, "daemon exit failed")
            invoke(env, ["/status"], 3, stderr="Error: NOT_RUNNING\n")
            invoke(env, ["stop", "--json"], 3,
                   stderr='{"ok":false,"error":"NOT_RUNNING"}\n')
        finally:
            # Cleanup only the child we launched, never an unknown daemon.
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=10)
    require(errors.read_bytes() == b"", "daemon stderr not empty")


def main():
    start = time.monotonic()
    code = 1
    print(f"[START] {datetime.now(timezone.utc).isoformat()}", flush=True)
    try:
        with tempfile.TemporaryDirectory(prefix="lanlink-cli-lifecycle-") as path:
            root = Path(path)
            env = os.environ.copy()
            for key in ("LANLINK_LOG_MAX_FILE_BYTES", "LANLINK_LOG_MAX_TOTAL_BYTES",
                        "LANLINK_LOG_RETENTION_DAYS"):
                env.pop(key, None)
            env.update(LANLINK_LOG_DIR=str(root), LANLINK_LOG_LEVEL="INFO")
            # Refuse to operate on an already running/unknown service.
            invoke(env, ["status", "--json"], 3,
                   stderr='{"ok":false,"error":"NOT_RUNNING"}\n')
            invoke(env, ["textstatus", "--json"], 3,
                   stderr='{"ok":false,"error":"NOT_RUNNING"}\n')
            cycle(root, env, False)
            cycle(root, env, True)
            logs = "".join(p.read_text(encoding="utf-8") for p in root.glob("*.log"))
            require(logs.count("event=stopped") == 2, "daemon stop logs missing")
            require("event=command_completed" in logs, "CLI success log missing")
            require("event=command_rejected" in logs, "CLI rejection log missing")
            require("private-test-argument" not in logs, "private argument in logs")
            require(str(root) not in logs, "full log path leaked")
            print("[PASS] C2c CLI absent, disabled, both subscriptions denied, still disabled")
            print("[PASS] CLI status/stop aliases, JSON, absence, convergence, exit and file logs")
        code = 0
    finally:
        print(f"[END] {datetime.now(timezone.utc).isoformat()} "
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
