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
python3 -c 'import socket, sys
with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
    s.settimeout(3)
    s.connect(sys.argv[1])
    assert s.recv(1) == b""
    print("[PASS] same UID admitted; no protocol response in B1")' "$endpoint"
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
