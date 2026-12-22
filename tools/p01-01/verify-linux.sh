#!/usr/bin/env bash
# Authorized, disposable Linux CI runner only; sudo is used for the negative test.
set -euo pipefail
start=$(date +%s)
tmp=$(mktemp -d /tmp/lanlink-ipc.XXXXXXXX)
pid=
finish() {
    rc=$?
    trap - EXIT
    if [[ -n "$pid" ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    rm -rf -- "$tmp"
    echo "[END] $(date -u +%FT%TZ) elapsed=$(( $(date +%s) - start ))s exit=$rc"
    exit "$rc"
}
trap finish EXIT
echo "[START] $(date -u +%FT%TZ)"
chmod 700 "$tmp"
rustc --edition=2024 tools/p01-01/unix_probe.rs -D warnings -o "$tmp/probe"
rustc --edition=2024 --test tools/p01-01/unix_probe.rs -D warnings -o "$tmp/tests"
"$tmp/tests"
timeout 20s "$tmp/probe" serve "$tmp/endpoint.sock" > "$tmp/server.log" 2>&1 &
pid=$!
for _ in $(seq 1 100); do
    if [[ -S "$tmp/endpoint.sock" ]] && [[ "$(stat -c '%a' "$tmp/endpoint.sock")" == 600 ]]; then
        break
    fi
    sleep 0.05
done
test "$(stat -c '%a' "$tmp")" = 700
test "$(stat -c '%a' "$tmp/endpoint.sock")" = 600
test "$(id -u)" != "$(id -u nobody)"
# Execute the actual connect syscall as a second OS identity, not a mocked permission result.
sudo -n -u nobody python3 -c 'import socket, sys
with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
    s.settimeout(3)
    try:
        s.connect(sys.argv[1])
    except PermissionError:
        print("[PASS] other UID denied by kernel")
    else:
        raise SystemExit("unexpected permitted connection")' "$tmp/endpoint.sock"
timeout 5s "$tmp/probe" client "$tmp/endpoint.sock"
wait "$pid"
pid=
cat "$tmp/server.log"
