"""Actual Linux daemon test; disposable CI account only (canonical endpoint)."""
import contextlib
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import time
from datetime import datetime, timezone

ENDPOINT = Path(f"/tmp/lanlink-{os.geteuid()}/v1.sock")
DAEMON = Path("target/release/lanlink-daemon").resolve()


def connect():
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.settimeout(3)
    try:
        sock.connect(str(ENDPOINT))
        return sock
    except BaseException:
        sock.close()
        raise


def request(sock, method, request_id="r-1"):
    payload = json.dumps(dict(v=1, kind="request", request_id=request_id,
                              method=method, params={})).encode()
    sock.sendall(struct.pack(">I", len(payload)) + payload)


def exact(sock, length, deadline):
    data = bytearray()
    while len(data) < length:
        remaining = deadline - time.monotonic()
        assert remaining > 0, "frame deadline"
        sock.settimeout(remaining)
        chunk = sock.recv(length - len(data))
        if not chunk:
            raise EOFError("connection closed")
        data.extend(chunk)
    return bytes(data)


def frame(sock, budget=3):
    deadline = time.monotonic() + budget
    length = struct.unpack(">I", exact(sock, 4, deadline))[0]
    assert 0 < length <= 65536
    return json.loads(exact(sock, length, deadline))


def control(method):
    with connect() as sock:
        request(sock, method)
        reply = frame(sock)
        assert reply == dict(v=1, kind="response", request_id="r-1", ok=True,
                             result={"state": "running" if method == "status" else "stopping"})


def subscribe(sock):
    request(sock, "subscribe")
    reply = frame(sock)
    assert reply["v"] == 1 and reply["kind"] == "response" and reply["request_id"] == "r-1"
    assert reply["ok"] is True
    return reply["result"]["subscription_id"]


def event(sock, subscription_id):
    value = frame(sock)
    assert value["v"] == 1 and value["kind"] == "event"
    assert value["subscription_id"] == subscription_id
    assert value["type"] == "fixture.message"
    assert value["data"] == {"text": "synthetic-fixture " * 400}
    return int(value["event_id"].removeprefix("e-"))


@contextlib.contextmanager
def daemon(root, fixture):
    assert not ENDPOINT.exists() and not ENDPOINT.is_symlink(), "unknown endpoint exists"
    env = os.environ.copy()
    for key in ("LANLINK_LOG_MAX_FILE_BYTES", "LANLINK_LOG_MAX_TOTAL_BYTES",
                "LANLINK_LOG_RETENTION_DAYS", "LANLINK_TEST_FIXTURE_EVENTS"):
        env.pop(key, None)
    env.update(LANLINK_LOG_DIR=str(root), LANLINK_LOG_LEVEL="INFO")
    if fixture:
        env["LANLINK_TEST_FIXTURE_EVENTS"] = "1"
    ready = root / "ready"
    stderr = root / "stderr"
    with ready.open("wb") as out, stderr.open("wb") as err:
        proc = subprocess.Popen([str(DAEMON), "--foreground"], env=env,
                                stdin=subprocess.DEVNULL, stdout=out, stderr=err)
        try:
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                assert proc.poll() is None, "daemon exited before readiness"
                if ready.read_bytes().strip() == b"READY":
                    break
                time.sleep(0.02)
            else:
                raise AssertionError("daemon not ready")
            yield proc
            assert proc.wait(timeout=10) == 0, "daemon exit failed"
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=10)
    assert not ENDPOINT.exists(), "endpoint not released"
    assert stderr.read_bytes() == b"", "daemon stderr not empty"


def capacity(root):
    with daemon(root, False) as proc, contextlib.ExitStack() as stack:
        clients = []
        ids = set()
        for _ in range(31):
            sock = stack.enter_context(connect())
            ids.add(subscribe(sock))
            clients.append(sock)
        assert len(ids) == 31
        with connect() as extra:
            request(extra, "subscribe")
            assert frame(extra) == dict(v=1, kind="response", request_id="r-1",
                                         ok=False, error={"code": "RESOURCE_LIMIT"})
        control("status")
        # Default operation never invents messages. No fixture timer enabled.
        clients[0].settimeout(0.25)
        try:
            clients[0].recv(1)
        except socket.timeout:
            pass
        else:
            raise AssertionError("unexpected event or closure")
        clients[0].close()
        control("status")
        replacement = stack.enter_context(connect())
        assert subscribe(replacement) not in ids
        # A partial request owns one slot but cannot stop other connections.
        clients[1].close()
        control("status")
        stalled = stack.enter_context(connect())
        stalled.sendall(b"\x00")
        before = time.monotonic()
        control("status")
        assert time.monotonic() - before < 2
        control("stop")
        assert proc.wait(timeout=5) == 0
    print("[PASS] no default fixtures, 31 subscriptions, capacity recovery, stalled request isolation, stop", flush=True)


def fanout(root):
    with daemon(root, True), contextlib.ExitStack() as stack:
        first = stack.enter_context(connect())
        first_id = subscribe(first)
        slow = stack.enter_context(connect())
        slow_id = subscribe(slow)
        assert first_id != slow_id
        # Both independently receive the same event after the second registered.
        slow_first = event(slow, slow_id)
        seen = event(first, first_id)
        deadline = time.monotonic() + 3
        while seen < slow_first:
            assert time.monotonic() < deadline
            seen = event(first, first_id)
        assert seen == slow_first
        # Stop reading slow; the fast stream must continue without gaps.
        # 120 events exceed the normal Unix socket buffer + 64 queued events.
        for i in range(120):
            following = event(first, first_id)
            assert following == seen + 1
            seen = following
            if i in (30, 90):
                control("status")
        # Drain slow only after sustained pressure. The server must either
        # explicitly terminate for overflow or disconnect (write deadline).
        terminal = False
        deadline = time.monotonic() + 8
        for _ in range(200):
            assert time.monotonic() < deadline
            try:
                value = frame(slow, min(3, deadline - time.monotonic()))
            except (EOFError, ConnectionResetError):
                terminal = True
                break
            if value["kind"] == "response":
                assert value == dict(v=1, kind="response", request_id="r-1",
                                     ok=False, error={"code": "SUBSCRIPTION_OVERFLOW"})
                terminal = True
                break
            assert value["subscription_id"] == slow_id and value["kind"] == "event"
        assert terminal, "slow subscriber did not terminate"
        # Fast subscriber may have accumulated a few frames while draining slow.
        assert event(first, first_id) == seen + 1
        replacement = stack.enter_context(connect())
        new_id = subscribe(replacement)
        assert new_id not in (first_id, slow_id)
        assert event(replacement, new_id) > slow_first
        control("stop")
    print("[PASS] actual fan-out, ordered events, slow subscriber termination, reconnect and active stop", flush=True)


def main():
    start = time.monotonic()
    code = 1
    print(f"[START] {datetime.now(timezone.utc).isoformat()}", flush=True)
    try:
        with tempfile.TemporaryDirectory(prefix="lanlink-subscriptions-") as path:
            root = Path(path)
            capacity(root)
            fanout(root)
            logs = "".join(p.read_text(encoding="utf-8") for p in root.glob("*.log"))
            assert logs.count("event=stopped") == 2
            assert "synthetic-fixture" not in logs and str(root) not in logs
            print("[PASS] lifecycle logs and synthetic body privacy", flush=True)
        code = 0
    finally:
        print(f"[END] {datetime.now(timezone.utc).isoformat()} "
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
