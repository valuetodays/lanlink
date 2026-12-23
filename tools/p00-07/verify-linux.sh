#!/usr/bin/env bash
# Run from any directory; the first argument is the extracted CI artifact root.
set -euo pipefail
root="$(cd -- "$1" && pwd)"
expected="$2"
[[ "$expected" =~ ^[0-9a-f]{40}$ ]]
start=$(date -u +%FT%TZ)
SECONDS=0
tmp=$(mktemp -d)
finish() {
    rc=$?
    trap - EXIT
    rm -rf -- "$tmp"
    printf '[END] %s elapsed=%ss exit=%s\n' "$(date -u +%FT%TZ)" "$SECONDS" "$rc"
    exit "$rc"
}
trap finish EXIT
printf '[START] %s\n' "$start"
echo "expected_commit=$expected"
printf 'os='; grep '^PRETTY_NAME=' /etc/os-release
printf 'architecture='; uname -m
printf 'glibc='; getconf GNU_LIBC_VERSION
for tool in rustc cargo; do
    if command -v "$tool" >/dev/null; then
        echo "$tool=present-on-PATH"
    else
        echo "$tool=not-on-PATH"
    fi
done
cd "$root"
# Preserve historical P00 artifacts and require all P01 files when schema=2.
{
    printf '%s\n' BUILD-MANIFEST.txt LICENSE debug/build-info.txt debug/lanlink release/build-info.txt release/lanlink
    if grep -Fxq 'artifact_schema=2' BUILD-MANIFEST.txt; then
        printf '%s\n' debug/daemon-build-info.txt debug/lanlink-daemon release/daemon-build-info.txt release/lanlink-daemon
    fi
} | LC_ALL=C sort > "$tmp/expected"
awk 'length($1)==64 && $1 ~ /^[0-9a-f]+$/ && NF==2 && $2 ~ /^[a-zA-Z0-9_.\/-]+$/ {print $2; next} {exit 1}' SHA256SUMS | LC_ALL=C sort > "$tmp/actual"
cmp "$tmp/expected" "$tmp/actual"
sha256sum --check SHA256SUMS
grep -Fx "git_commit=$expected" BUILD-MANIFEST.txt
grep -Fx 'target=x86_64-unknown-linux-gnu' BUILD-MANIFEST.txt
chmod +x release/lanlink
unset LANLINK_LOG_MAX_FILE_BYTES LANLINK_LOG_MAX_TOTAL_BYTES LANLINK_LOG_RETENTION_DAYS
export LANLINK_LOG_DIR="$tmp/logs" LANLINK_LOG_LEVEL=INFO
invoke() {
    local expected_rc="$1" rc=0
    shift
    timeout 10s ./release/lanlink "$@" > "$tmp/out" 2> "$tmp/err" || rc=$?
    if [[ "$rc" != "$expected_rc" ]]; then
        echo "[FAIL] expected exit=$expected_rc actual=$rc"
        return 1
    fi
    if [[ "$rc" == 0 ]]; then
        test ! -s "$tmp/err"
    else
        test ! -s "$tmp/out"
        test -s "$tmp/err"
    fi
}
invoke 0 /help
grep -F 'Usage: lanlink' "$tmp/out"
invoke 0 /version
grep -Fx 'lanlink 0.1.0-dev' "$tmp/out"
invoke 0 /buildinfo
cmp "$tmp/out" release/build-info.txt
grep -Fx "git_commit=$expected" "$tmp/out"
grep -Fx 'profile=release' "$tmp/out"
grep -Fx 'target=x86_64-unknown-linux-gnu' "$tmp/out"
echo '[PASS] CLI and build provenance'
invoke 2 /sendtext /to:example synthetic-private-message
grep -F 'unsupported command' "$tmp/err"
if grep -Fq 'synthetic-private-message' "$tmp/err"; then exit 1; fi
grep -Fq 'event=started' "$tmp/logs/"*.log
grep -Fq 'event=command_completed' "$tmp/logs/"*.log
grep -Fq 'event=command_rejected' "$tmp/logs/"*.log
grep -Fq "commit=$expected" "$tmp/logs/"*.log
if grep -Fq 'synthetic-private-message' "$tmp/logs/"*.log; then exit 1; fi
echo '[PASS] rejection, file logging, privacy'
export LANLINK_LOG_DIR="$tmp/not-a-directory"
printf synthetic > "$LANLINK_LOG_DIR"
invoke 1 /version
grep -F 'initialize file logging' "$tmp/err"
export LANLINK_LOG_LEVEL=OFF
invoke 0 /version
grep -Fx 'lanlink 0.1.0-dev' "$tmp/out"
echo '[PASS] log failure and OFF'
echo '[PASS] P00.07 binary smoke'
