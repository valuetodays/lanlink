"""Mixed local IPC regression against downloaded Release binaries, hosted CI only."""
import contextlib
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import importlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent / "p01-04"))
cli = importlib.import_module("verify-cli-subscriptions")
native = cli.native
WINDOWS = os.name == "nt"


def hosted_only():
    assert os.environ.get("GITHUB_ACTIONS") == "true"
    assert os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
    for key in ("LANLINK_LOG_MAX_FILE_BYTES", "LANLINK_LOG_MAX_TOTAL_BYTES",
                "LANLINK_LOG_RETENTION_DAYS", "LANLINK_TEST_FIXTURE_EVENTS"):
        os.environ.pop(key, None)


def call(root, *args, code=0):
    result = cli.call(root, *args)
    assert result.returncode == code, f"{args[0]} exit={result.returncode}, expected={code}"
    if code == 0:
        assert not result.stderr
        return json.loads(result.stdout)
    assert not result.stdout
    return json.loads(result.stderr)


def absent(root):
    assert call(root, "status", "--json", code=3)["error"] == "NOT_RUNNING"


def status(root):
    assert call(root, "status", "--json") == {"ok": True, "state": "running"}


def disabled_users(root):
    assert call(root, "users", "--json") == {
        "ok": True, "discovery": "disabled", "total": 0, "peers": []
    }


def users(root):
    root.mkdir()
    for alias in ("users", "/users"):
        assert call(root, alias, "--json", code=3) == {"ok": False, "error": "NOT_RUNNING"}
    absent(root)
    with native.daemon(root, False):
        expected = {"ok": True, "discovery": "disabled", "total": 0, "peers": []}
        for alias in ("users", "/users"):
            assert call(root, alias, "--json") == expected
            result = cli.call(root, alias)
            assert result.returncode == 0 and not result.stderr
            assert result.stdout.strip() == b"Discovery disabled; no devices observed."
        with native.connect() as client:
            native.request(client, "users")
            response = native.frame(client)
            assert response == {"v": 1, "kind": "response", "request_id": "r-1",
                                "ok": True, "result": {"discovery": "disabled", "total": 0, "peers": []}}
        status(root)
        native.control("stop")
    absent(root)
    assert call(root, "users", "--json", code=3)["error"] == "NOT_RUNNING"
    print("[PASS] disabled users query, alias/text/JSON/native IPC and absent daemon", flush=True)


def receive(root):
    event = call(root, "receive", "--timeout", "5", "--json")
    assert event["kind"] == "event" and event["type"] == "fixture.message"
    assert event["data"] == {"text": "synthetic-fixture " * 400}
    return event["subscription_id"]


def validate_listener(values):
    assert len(values) >= 3
    ids = [int(e["event_id"].removeprefix("e-")) for e in values]
    assert all(b == a + 1 for a, b in zip(ids, ids[1:]))
    assert len({e["subscription_id"] for e in values}) == 1
    assert all(e["data"] == {"text": "synthetic-fixture " * 400} for e in values)
    return values[0]["subscription_id"], set(ids)


def mixed(root):
    root.mkdir()
    absent(root)
    with native.daemon(root, True), contextlib.ExitStack() as stack:
        listeners = [
            stack.enter_context(cli.listener(root, f"listener-{i}", "listen", "--jsonl"))
            for i in range(4)
        ]
        for child, out, _ in listeners:
            cli.await_events(child, out)

        subscriptions = set()
        with ThreadPoolExecutor(max_workers=20) as pool:
            for _ in range(3):
                # Each round releases 8 receive + 8 status + 4 users calls simultaneously.
                barrier = threading.Barrier(20)

                def run(action):
                    barrier.wait(timeout=5)
                    return action(root)

                futures = [pool.submit(run, receive) for _ in range(8)]
                futures += [pool.submit(run, status) for _ in range(8)]
                futures += [pool.submit(run, disabled_users) for _ in range(4)]
                for future in futures[:8]:
                    subscription = future.result(timeout=20)
                    assert subscription not in subscriptions
                    subscriptions.add(subscription)
                for future in futures[8:]:
                    future.result(timeout=20)
        assert len(subscriptions) == 24
        views = [validate_listener(cli.lines(out)) for _, out, _ in listeners]
        assert len({sub for sub, _ in views}) == 4
        assert not subscriptions.intersection(sub for sub, _ in views)
        assert set.intersection(*(ids for _, ids in views))
        for child, _, err in listeners[:2]:
            cli.interrupt(child)
            assert child.wait(timeout=10) == 130
            assert json.loads(err.read_bytes())["error"] == "CANCELLED"
        remaining = [(child, out, len(cli.lines(out))) for child, out, _ in listeners[2:]]
        status(root)
        assert receive(root) not in subscriptions
        # Require fresh delivery on each surviving listener after cancellation.
        deadline = time.monotonic() + 5
        while not all(len(cli.lines(out)) > count for _, out, count in remaining):
            assert all(child.poll() is None for child, _, _ in remaining)
            assert time.monotonic() < deadline, "surviving listeners stopped receiving"
            time.sleep(0.02)
        assert call(root, "stop", "--json") == {"ok": True, "state": "stopped"}
        for child, _, err in listeners[2:]:
            assert child.wait(timeout=10) == 12
            assert json.loads(err.read_bytes())["error"] == "DISCONNECTED"
    absent(root)
    print("[PASS] mixed 4 listeners, 24 receives, 24 status calls, 12 users calls, ordered fan-out and cancellation", flush=True)


def permission(root):
    root.mkdir()
    absent(root)
    with native.daemon(root, False):
        status(root)
        if WINDOWS:
            result = subprocess.run(
                ["powershell.exe", "-NoProfile", "-NonInteractive", "-File",
                 str(ROOT / "check-windows-other-user.ps1")],
                capture_output=True, text=True, timeout=40,
            )
            # Helper emits fixed markers and sanitized failure details only.
            print(result.stdout, end="", flush=True)
            assert result.returncode == 0, "Windows other-account fixture failed"
            assert "independent non-admin interactive SID denied" in result.stdout
            assert "temporary local user removed" in result.stdout
        else:
            assert native.ENDPOINT.parent.stat().st_mode & 0o777 == 0o700
            assert native.ENDPOINT.stat().st_mode & 0o777 == 0o600
            code = """import os, socket, sys
assert os.geteuid() != int(sys.argv[2])
with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
    s.settimeout(3)
    try:
        s.connect(sys.argv[1])
    except PermissionError:
        print("[PASS] different UID denied by production Unix socket")
    else:
        raise SystemExit("unexpected permitted connection")
"""
            result = subprocess.run(
                ["sudo", "-n", "-u", "nobody", "python3", "-c", code,
                 str(native.ENDPOINT), str(os.geteuid())],
                capture_output=True, text=True, timeout=10,
            )
            assert result.returncode == 0
            assert "different UID denied" in result.stdout
            print(result.stdout, end="", flush=True)
        status(root)
        native.control("stop")
    absent(root)


def capacity(root):
    root.mkdir()
    with native.daemon(root, False):
        # Hold 31 raw subscriptions and verify the control slot in two cycles.
        for _ in range(2):
            with contextlib.ExitStack() as stack:
                ids = set()
                for _ in range(31):
                    client = stack.enter_context(native.connect())
                    ids.add(native.subscribe(client))
                assert len(ids) == 31
                with native.connect() as extra:
                    native.request(extra, "subscribe")
                    assert native.frame(extra)["error"]["code"] == "RESOURCE_LIMIT"
                status(root)
                disabled_users(root)
            # Status proves liveness; allow one bounded polling window to release sockets.
            time.sleep(0.2)
        with native.connect() as truncated:
            truncated.sendall(struct.pack(">I", 16) + b"{")
        with native.connect() as invalid:
            invalid.sendall(struct.pack(">I", 65537))
            assert invalid.recv(1) == b""
        with native.connect() as stalled:
            stalled.sendall(b"\x00")
            status(root)
            stalled.settimeout(8)
            assert stalled.recv(1) == b""
        assert call(root, "receive", "--timeout", "1", "--json", code=5)["error"] == "TIMEOUT"
        status(root)
        native.control("stop")
    absent(root)
    print("[PASS] two 31-slot cycles, users at capacity, capacity refusal, partial/oversize frames, timeout and recovery", flush=True)


@contextlib.contextmanager
def owned_daemon(root, name):
    # Used for forced-exit testing only. Caller proved endpoint absence before
    # the first launch; the second launch may recover only our own stale endpoint.
    env = cli.environment(root)
    env["LANLINK_TEST_FIXTURE_EVENTS"] = "1"
    ready = root / (name + ".ready")
    with ready.open("wb") as out, (root / (name + ".stderr")).open("wb") as err:
        child = subprocess.Popen([str(native.DAEMON), "--foreground"], env=env,
                                 stdin=subprocess.DEVNULL, stdout=out, stderr=err)
        try:
            end = time.monotonic() + 10
            while time.monotonic() < end:
                assert child.poll() is None
                if ready.read_bytes().strip() == b"READY":
                    break
                time.sleep(0.02)
            else:
                raise AssertionError("daemon readiness timeout")
            yield child
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=10)


def forced_recovery(root):
    root.mkdir()
    absent(root)
    if WINDOWS:
        assert native.absent()
    else:
        assert not native.ENDPOINT.exists() and not native.ENDPOINT.is_symlink()
    with owned_daemon(root, "first") as daemon:
        with cli.listener(root, "before-kill", "listen", "--jsonl") as (child, out, err):
            cli.await_events(child, out)
            # Kill only a process we own, not a PID obtained from the system.
            daemon.kill()
            assert daemon.wait(timeout=10) != 0
            assert child.wait(timeout=10) == 12
            assert json.loads(err.read_bytes())["error"] == "DISCONNECTED"
    absent(root)
    with owned_daemon(root, "recovered") as daemon:
        status(root)
        receive(root)
        assert call(root, "stop", "--json") == {"ok": True, "state": "stopped"}
        assert daemon.wait(timeout=10) == 0
    absent(root)
    logs = "".join(p.read_text(encoding="utf-8") for p in root.glob("lanlink-daemon-*.log"))
    assert logs.count("event=started") == 2 and logs.count("event=stopped") == 1
    print("[PASS] forced owned daemon exit disconnects listener, restart and graceful stop", flush=True)


def main():
    hosted_only()
    assert len(sys.argv) == 2
    binaries = Path(sys.argv[1]).resolve()
    suffix = ".exe" if WINDOWS else ""
    cli.CLI = binaries / ("lanlink" + suffix)
    native.DAEMON = binaries / ("lanlink-daemon" + suffix)
    assert cli.CLI.is_file() and native.DAEMON.is_file()
    start = time.monotonic()
    print("[START]", datetime.now(timezone.utc).isoformat(), flush=True)
    code = 1
    try:
        with tempfile.TemporaryDirectory(prefix="lanlink-integrated-") as tmp:
            root = Path(tmp)
            users(root / "users")
            permission(root / "permission")
            mixed(root / "mixed")
            capacity(root / "capacity")
            forced_recovery(root / "recovery")
            logs = "".join(p.read_text(encoding="utf-8") for p in root.rglob("*.log"))
            assert "event=command_completed" in logs and "event=command_rejected" in logs
            assert "synthetic-fixture" not in logs and str(root) not in logs
            print("[PASS] file logs, synthetic body and temp path privacy", flush=True)
        code = 0
    finally:
        print("[END]", datetime.now(timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)


if __name__ == "__main__":
    main()
