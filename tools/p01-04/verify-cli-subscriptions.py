"""Release CLI/daemon subscription integration, disposable CI account only."""
import contextlib
from datetime import datetime, timezone
import importlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

WINDOWS = os.name == "nt"
native = importlib.import_module(
    "verify-windows-subscriptions" if WINDOWS else "verify-linux-subscriptions"
)
CLI = Path("target/release/lanlink" + (".exe" if WINDOWS else "")).resolve()


def environment(root):
    env = os.environ.copy()
    env.update(LANLINK_LOG_DIR=str(root), LANLINK_LOG_LEVEL="INFO",
               MSYS2_ARG_CONV_EXCL="*")
    return env


def call(root, *args):
    return subprocess.run([str(CLI), *args], env=environment(root),
                          capture_output=True, timeout=15)


@contextlib.contextmanager
def listener(root, name, *args):
    out = root / (name + ".out")
    err = root / (name + ".err")
    with out.open("wb") as stdout, err.open("wb") as stderr:
        child = subprocess.Popen(
            [str(CLI), *args], env=environment(root), stdout=stdout, stderr=stderr,
            stdin=subprocess.DEVNULL,
            creationflags=subprocess.CREATE_NEW_CONSOLE if WINDOWS else 0,
            start_new_session=not WINDOWS,
        )
        try:
            yield child, out, err
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=10)


def interrupt(child):
    if WINDOWS:
        # A private console avoids signalling the daemon or the CI runner.
        # The helper attaches to it and ignores the Ctrl+C it generates.
        script = """import ctypes, sys, time
k = ctypes.WinDLL("kernel32", use_last_error=True)
k.FreeConsole()
assert k.AttachConsole(int(sys.argv[1])), ctypes.get_last_error()
assert k.SetConsoleCtrlHandler(None, 1), ctypes.get_last_error()
assert k.GenerateConsoleCtrlEvent(0, 0), ctypes.get_last_error()
time.sleep(0.2)
"""
        subprocess.run([sys.executable, "-c", script, str(child.pid)],
                       creationflags=subprocess.CREATE_NO_WINDOW,
                       check=True, timeout=10)
    else:
        child.send_signal(signal.SIGINT)


def lines(path):
    return [json.loads(line) for line in path.read_bytes().split(b"\n")[:-1]]


def await_events(child, path):
    end = time.monotonic() + 8
    while time.monotonic() < end:
        assert child.poll() is None
        events = lines(path)
        if len(events) >= 3:
            return events
        time.sleep(0.025)
    raise AssertionError("listener did not receive events")


def main(root):
    missing = call(root, "/receive", "/timeout:1", "--json")
    assert missing.returncode == 3 and not missing.stdout
    assert json.loads(missing.stderr)["error"] == "NOT_RUNNING"
    invalid = call(root, "receive", "--timeout", "0")
    assert invalid.returncode == 2 and not invalid.stdout

    idle = root / "idle"
    idle.mkdir()
    with native.daemon(idle, False):
        began = time.monotonic()
        result = call(idle, "/receive", "/timeout:1", "--json")
        assert result.returncode == 5 and result.stdout == b""
        assert json.loads(result.stderr)["error"] == "TIMEOUT"
        assert 1 <= time.monotonic() - began < 10
        assert call(idle, "status").stdout.strip() == b"running"
        with listener(idle, "cancel", "listen", "--jsonl") as (child, out, err):
            time.sleep(0.5)
            assert child.poll() is None
            interrupt(child)
            assert child.wait(timeout=10) == 130
            assert not out.read_bytes()
            assert json.loads(err.read_bytes())["error"] == "CANCELLED"
        assert call(idle, "status").stdout.strip() == b"running"
        with contextlib.ExitStack() as stack:
            for _ in range(31):
                sock = stack.enter_context(native.connect())
                native.subscribe(sock)
        with listener(idle, "disconnect", "listen", "--jsonl") as (child, out, err):
            # The CLI is waiting for a new event; the idle daemon has no fixture.
            time.sleep(0.5)
            assert child.poll() is None
            native.control("stop")
            assert child.wait(timeout=10) == 12
            assert not out.read_bytes()
            assert json.loads(err.read_bytes())["error"] == "DISCONNECTED"
    print("[PASS] no daemon, invalid arguments, idle timeout, disconnect")

    active = root / "active"
    active.mkdir()
    with native.daemon(active, True):
        with listener(active, "one", "/listen", "--jsonl") as (first, out1, err1):
            with listener(active, "two", "listen", "--json") as (second, out2, err2):
                await_events(first, out1)
                await_events(second, out2)
                one = await_events(first, out1)
                two = await_events(second, out2)
                assert one[0]["subscription_id"] != two[0]["subscription_id"]
                for values in (one, two):
                    ids = [int(event["event_id"][2:]) for event in values]
                    assert ids == sorted(set(ids))
                    assert all(event["type"] == "fixture.message" for event in values)
                assert {e["event_id"] for e in one} & {e["event_id"] for e in two}
                result = call(active, "receive", "--timeout", "3", "--json")
                assert result.returncode == 0 and not result.stderr
                assert json.loads(result.stdout)["data"]["text"] == "synthetic-fixture " * 400
                result = call(active, "/receive", "/timeout:3")
                assert result.returncode == 0 and not result.stderr
                assert result.stdout.decode().splitlines() == ["synthetic-fixture " * 400]
                for child, err in ((first, err1), (second, err2)):
                    interrupt(child)
                    assert child.wait(timeout=10) == 130
                    assert json.loads(err.read_bytes())["error"] == "CANCELLED"
                assert call(active, "status").stdout.strip() == b"running"
        assert call(active, "receive", "--timeout", "3").returncode == 0
        native.control("stop")
    print("[PASS] concurrent CLI fan-out, JSON/JSONL/text, Ctrl+C, capacity recovery")
    logs = "".join(p.read_text(encoding="utf-8") for p in root.rglob("*.log"))
    assert "event=command_completed" in logs and "event=command_rejected" in logs
    assert "synthetic-fixture" not in logs
    print("[PASS] file logs and body privacy")


if __name__ == "__main__":
    start = time.monotonic()
    print("[START]", datetime.now(timezone.utc).isoformat(), flush=True)
    code = 1
    try:
        with tempfile.TemporaryDirectory(prefix="lanlink-cli-events-") as tmp:
            main(Path(tmp))
        code = 0
    finally:
        print("[END]", datetime.now(timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)
