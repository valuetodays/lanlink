#!/usr/bin/env bash
# Disposable, authorized Linux CI runner only; exercises the actual binary.
set -euo pipefail
start=$(date +%s)
tmp=$(mktemp -d)
endpoint="/tmp/lanlink-$(id -u)/v1.sock"
pid=
finish() {
    rc=$?
    trap - EXIT
    if [[ -n "$pid" ]]; then
        kill -KILL "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    rm -rf -- "$tmp"
    echo "[END] $(date -u +%FT%TZ) elapsed=$(( $(date +%s) - start ))s exit=$rc"
    exit "$rc"
}
trap finish EXIT
echo "[START] $(date -u +%FT%TZ)"
test ! -e "$endpoint"
test ! -L "$endpoint"
mkdir -m 700 "$tmp/session-a" "$tmp/session-b" "$tmp/log"
export LANLINK_LOG_DIR="$tmp/log"
export LANLINK_LOG_LEVEL=INFO
bin=target/release/lanlink-daemon
start_daemon() {
    env "$@" "$bin" --foreground > "$tmp/stdout" 2> "$tmp/stderr" &
    pid=$!
    for _ in $(seq 1 100); do
        if grep -Fxq READY "$tmp/stdout"; then
            return 0
        fi
        kill -0 "$pid"
        sleep 0.05
    done
    return 1
}
reject_duplicate() {
    local rc=0
    timeout 5s env "$@" "$bin" --foreground > "$tmp/duplicate" 2>&1 || rc=$?
    test "$rc" -eq 1
    grep -Fq 'ownership unavailable' "$tmp/duplicate"
    kill -0 "$pid"
}
start_daemon XDG_RUNTIME_DIR="$tmp/session-a"
test "$(stat -c '%a' "$(dirname "$endpoint")")" = 700
test "$(stat -c '%a' "$endpoint")" = 600
reject_duplicate XDG_RUNTIME_DIR="$tmp/session-b"
reject_duplicate -u XDG_RUNTIME_DIR
echo '[PASS] actual daemon excludes other XDG sessions'
test "$(id -u)" != "$(id -u nobody)"
sudo -n -u nobody python3 -c 'import socket, sys
with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
    s.settimeout(3)
    try:
        s.connect(sys.argv[1])
    except PermissionError:
        print("[PASS] different UID denied by kernel")
    else:
        raise SystemExit("unexpected permitted connection")' "$endpoint"
control() {
    python3 - "$endpoint" "$1" <<'PY'
import json
import socket
import struct
import sys
import time

def connect():
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(7)
    s.connect(sys.argv[1])
    return s

def exact(s, count):
    data = b""
    while len(data) < count:
        chunk = s.recv(count - len(data))
        assert chunk, "truncated response"
        data += chunk
    return data

method = sys.argv[2]
if method == "bad":
    with connect() as s:
        s.sendall(struct.pack(">I", 65537))
        assert s.recv(1) == b""
    with connect() as s:
        start = time.monotonic()
        s.sendall(b"\x00")
        assert s.recv(1) == b""
        elapsed = time.monotonic() - start
        assert 4 <= elapsed <= 7, elapsed
    print("[PASS] oversized and stalled frames rejected")
elif method == "json":
    escaped = br'{"params":{},"method":"st\u0061tus","request_id":"r\u002d1","kind":"request","v":1}'
    with connect() as s:
        s.sendall(struct.pack(">I", len(escaped)) + escaped)
        size = struct.unpack(">I", exact(s, 4))[0]
        assert 0 < size <= 65536
        assert json.loads(exact(s, size)) == {
            "v": 1, "kind": "response", "request_id": "r-1",
            "ok": True, "result": {"state": "running"}
        }
    for body in (
        escaped.replace(b'"v":1', br'"v":1,"\u0076":1'),
        escaped.replace(b'"v":1', b'"v":2'),
        escaped.replace(b'"params":{}', b'"params":[]'),
    ):
        with connect() as s:
            s.sendall(struct.pack(">I", len(body)) + body)
            assert s.recv(1) == b""
    print("[PASS] JSON escapes, duplicate fields, version and object shape")
else:
    with connect() as s:
        body = json.dumps(dict(v=1, kind="request", request_id="r-1",
                               method=method, params={})).encode()
        frame = struct.pack(">I", len(body)) + body
        s.sendall(frame)
        size = struct.unpack(">I", exact(s, 4))[0]
        assert 0 < size <= 65536
        reply = json.loads(exact(s, size))
        assert reply["v"] == 1 and reply["kind"] == "response"
        assert reply["request_id"] == "r-1"
        if method == "unknown":
            assert reply["ok"] is False and reply["error"]["code"] == "UNKNOWN_METHOD"
        else:
            assert reply["ok"] is True
            assert reply["result"]["state"] == ("running" if method == "status" else "stopping")
    print("[PASS] actual daemon " + method)
PY
}
control status
control bad
control unknown
control json
control status
kill -KILL "$pid"
rc=0
wait "$pid" || rc=$?
pid=
test "$rc" -eq 137
test -S "$endpoint"
start_daemon -u XDG_RUNTIME_DIR
echo '[PASS] forced exit stale socket recovered'
kill -TERM "$pid"
for _ in $(seq 1 100); do
    if ! kill -0 "$pid" 2>/dev/null; then
        break
    fi
    sleep 0.05
done
if kill -0 "$pid" 2>/dev/null; then
    exit 1
fi
wait "$pid"
pid=
test ! -e "$endpoint"
grep -rFq 'event=stopped' "$tmp/log"
echo '[PASS] SIGTERM graceful exit, socket removed and stop logged'
start_daemon -u XDG_RUNTIME_DIR
control status
control stop
for _ in $(seq 1 100); do
    if ! kill -0 "$pid" 2>/dev/null; then
        break
    fi
    sleep 0.05
done
if kill -0 "$pid" 2>/dev/null; then
    exit 1
fi
wait "$pid"
pid=
test ! -e "$endpoint"
echo '[PASS] IPC stop graceful exit and endpoint cleanup'
