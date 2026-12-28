"""Dedicated CI user only: actual desktop worker and foreground daemon."""
import json
import os
import sys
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


def verify_build_info(root, env):
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version=1",
         "--manifest-path", "apps/desktop/Cargo.toml"], timeout=30,
    )
    version = next(p["version"] for p in json.loads(metadata)["packages"]
                   if p["name"] == "lanlink-desktop")
    sha = env.get("LANLINK_BUILD_COMMIT", "unknown")
    tag = env.get("LANLINK_BUILD_TAG", "unknown")
    if env.get("GITHUB_ACTIONS") == "true":
        checkout = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True, timeout=5)
        require(sha == env["GITHUB_SHA"] == checkout.strip(), "unexpected checkout")
        expected_tag = env["GITHUB_REF_NAME"] if env["GITHUB_REF_TYPE"] == "tag" else "none"
        require(tag == expected_tag, "unexpected tag")
    target = "x86_64-pc-windows-msvc" if os.name == "nt" else "x86_64-unknown-linux-gnu"
    report = (f"product=lanlink-desktop\nversion={version}\ngit_commit={sha}\n"
              f"git_tag={tag}\ntarget={target}\nprofile=release\n")
    sandbox = root / "offline"
    isolated = dict(env, LANLINK_BUILD_COMMIT="f" * 40, LANLINK_BUILD_TAG="runtime-tag",
                    LANLINK_BUILD_TARGET="runtime-target", LANLINK_BUILD_PROFILE="runtime-profile",
                    LANLINK_LOG_DIR=str(sandbox / "logs"), DISPLAY="", HOME=str(sandbox),
                    XDG_STATE_HOME=str(sandbox / "state"), XDG_CONFIG_HOME=str(sandbox / "config"),
                    LOCALAPPDATA=str(sandbox / "local"), APPDATA=str(sandbox / "roaming"))
    invoke([str(DESKTOP), "--build-info"], isolated, 0, stdout=report, timeout=10)
    invoke([str(DESKTOP), "--build-info", "--window-smoke"], isolated, 1,
           stderr="Unsupported desktop arguments\n", timeout=10)
    require(not sandbox.exists(), "offline build query created state")
    print(f"[PASS] 04B6 Release version={version} commit={sha} tag={tag} "
          f"target={target} profile=release", flush=True)


def desktop_refusal(env, frame, expected):
    # Invalid review cannot equal any nonempty native snapshot. No real LAN grant.
    args = [str(DAEMON), "--foreground", "--desktop-discovery-v1", "4294967295",
            "192.0.2.10/24", "synthetic-alias", "synthetic-host", "--ack-plaintext"]
    result = subprocess.run(args, env=env, input=frame, capture_output=True, timeout=12)
    require(result.returncode == 1 and result.stdout.strip() == expected,
            "desktop launch did not fail closed")
    require(b"synthetic" not in result.stderr and b"192.0.2" not in result.stderr,
            "private launch arguments exposed")


def cycle(root, env):
    # Refuse to operate on an existing or unknown daemon.
    invoke([str(CLI), "status"], env, 3, stderr="Error: NOT_RUNNING\n")
    invoke([str(DESKTOP), "--status-probe"], env, 3, "NOT_RUNNING\n")
    invoke([str(DESKTOP), "--devices-probe"], env, 3, "NOT_RUNNING\n", timeout=35)
    invalid = b"\x00\x00\x00\x01x"
    desktop_refusal(env, invalid[:-1], b"FAILED")
    desktop_refusal(env, invalid, b"REJECTED")
    invoke([str(CLI), "status"], env, 3, stderr="Error: NOT_RUNNING\n")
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
            desktop_refusal(env, invalid, b"OCCUPIED")
            require(proc.poll() is None, "desktop launch replaced existing owner")
            print("[PASS] 04B5b Release truncation, invalid scope and existing owner", flush=True)
            for _ in range(2):
                invoke([str(DESKTOP), "--status-probe"], env, 0, "RUNNING\n")
                invoke([str(DESKTOP), "--devices-probe"], env, 0, "DISABLED\n", timeout=35)
                require(proc.poll() is None, "desktop query stopped daemon")
            if os.name != "nt":
                invoke(["timeout", "30s", "xvfb-run", "-a", str(DESKTOP), "--window-smoke"],
                       env, 0, "[PASS] desktop native window and real status, subscription and devices queries\n",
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


def verify_disabled_text(env):
    status = [str(CLI), "textstatus", "--json"]
    disabled = '{"ok":true,"state":"disabled","session":null}\n'
    denied = '{"ok":false,"error":"ACCESS_DENIED"}\n'
    invoke(status, env, 0, disabled, timeout=6)
    invoke([str(CLI), "receivetext", "--timeout", "1", "--json"],
           env, 4, stderr=denied, timeout=6)
    target = "1/192.0.2.2:2425/616c6c6f776564/686f7374"
    result = subprocess.run(
        [str(CLI), "sendtext", "--subscribe", "--stdin", "--json", "--to", target],
        env=env, input="private-disabled-body", text=True, capture_output=True, timeout=6,
    )
    require(result.returncode == 4 and not result.stdout and result.stderr == denied,
            "disabled send did not fail closed")
    invoke(status, env, 0, disabled, timeout=6)


def watch_cycle(root, env, mode, *, crash=False):
    # Separate from the manual query log-count checks. No LAN or fixture source.
    invoke([str(CLI), "status"], env, 3, stderr="Error: NOT_RUNNING\n")
    prefix = mode[2:]
    output = root / f"{prefix}-stdout.txt"
    errors = root / f"{prefix}-stderr.txt"
    before = "".join(p.read_text(encoding="utf-8") for p in root.glob("lanlink-desktop-*.log"))

    def wait_phase(expected):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            lines = output.read_bytes().rpartition(b"\n")[0].splitlines()
            if lines == expected:
                return
            require(lines == expected[:len(lines)], "unexpected subscription probe phase")
            require(watch.poll() is None, "subscription probe exited too early")
            time.sleep(0.02)
        raise AssertionError("subscription probe phase timed out")

    def daemon_cycle(index, expected):
        ready = root / f"{prefix}-daemon-{index}-ready.txt"
        errfile = root / f"{prefix}-daemon-{index}-stderr.txt"
        with ready.open("wb") as out, errfile.open("wb") as err:
            proc = subprocess.Popen([str(DAEMON), "--foreground"], env=env,
                                    stdin=subprocess.DEVNULL, stdout=out, stderr=err)
            try:
                deadline = time.monotonic() + 10
                while time.monotonic() < deadline:
                    require(proc.poll() is None, "watch daemon exited before readiness")
                    if ready.read_bytes().strip() == b"READY":
                        break
                    time.sleep(0.02)
                else:
                    raise AssertionError("watch daemon readiness timed out")
                wait_phase(expected)
                if index == 2:
                    require(watch.wait(timeout=10) == 0, "subscription probe exit failed")
                require(proc.poll() is None, "watch unexpectedly stopped daemon")
                invoke([str(CLI), "status"], env, 0, "running\n")
                if crash:
                    verify_disabled_text(env)
                if crash and index == 1:
                    require(watch.poll() is None and proc.poll() is None, "lost owner before kill")
                    proc.kill()
                    require(proc.wait(timeout=10) != 0, "expected abnormal daemon exit")
                else:
                    invoke([str(CLI), "stop"], env, 0, "stopped\n")
                    require(proc.wait(timeout=10) == 0, "watch daemon exit failed")
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=10)
        require(errfile.read_bytes() == b"", "watch daemon stderr not empty")

    with output.open("wb") as out, errors.open("wb") as err:
        watch = subprocess.Popen([str(DESKTOP), mode], env=env,
                                 stdin=subprocess.DEVNULL, stdout=out, stderr=err)
        try:
            wait_phase([b"ABSENT"])
            daemon_cycle(1, [b"ABSENT", b"CONNECTED"])
            wait_phase([b"ABSENT", b"CONNECTED", b"LOST"])
            daemon_cycle(2, [b"ABSENT", b"CONNECTED", b"LOST", b"RECONNECTED"])
        finally:
            if watch.poll() is None:
                watch.kill()
                watch.wait(timeout=10)
    require(errors.read_bytes() == b"", "subscription probe stderr not empty")
    logs = "".join(p.read_text(encoding="utf-8") for p in root.glob("lanlink-desktop-*.log"))
    require(logs.count("event=subscription_changed") - before.count("event=subscription_changed") >= 4,
            "watch transition logs missing")
    if mode == "--live-probe":
        require(logs.count("event=devices_checked") - before.count("event=devices_checked") == 2,
                "expected a fresh device query after both connections")
    require(str(root) not in logs, "log path leaked")
    if crash:
        invoke([str(CLI), "status"], env, 3, stderr="Error: NOT_RUNNING\n")
        records = b"".join(path.read_bytes() for path in root.glob("*.log"))
        require(b"command_completed" in records and b"private-disabled-body" not in records
                and b"192.0.2." not in records and b"616c6c6f776564" not in records,
                "missing CLI log or leaked private values")
        print("[PASS] P03.05A1 owned daemon killed, Desktop reconnected, "
              "CLI text denied before and after restart, private logs", flush=True)
    else:
        print(f"[PASS] {prefix}: absent, connect, daemon exit, reconnect; independent daemon", flush=True)


def test_binary(name, *selection):
    # Resolve only the artifact built by this Cargo invocation, never a stale glob.
    result = subprocess.run(
        ["cargo", "test", "--locked", "--no-run", "--message-format=json",
         "--bin", name, *selection],
        stdout=subprocess.PIPE, text=True, check=True, timeout=180,
    )
    artifacts = [json.loads(line) for line in result.stdout.splitlines()]
    candidates = [item for item in artifacts
                  if item["reason"] == "compiler-artifact" and item["target"]["name"] == name
                  and item["profile"]["test"] and item["executable"]]
    require(len(candidates) == 1, "expected exactly one test binary for " + name)
    candidate = candidates[0]
    if "--release" in selection:
        profile = candidate["profile"]
        require(profile["opt_level"] == "3" and not profile["debug_assertions"],
                "expected optimized Release test profile")
        print("[PASS] Cargo selected optimized Release test artifact", flush=True)
    return Path(candidate["executable"]).resolve(strict=True)


def private_receive():
    desktop = test_binary("lanlink-desktop", "--manifest-path", "apps/desktop/Cargo.toml")
    daemon = test_binary("lanlink-daemon", "-p", "lanlink-daemon")
    env = {k: v for k, v in os.environ.items() if not k.startswith("LANLINK_")}
    subprocess.run(
        ["dbus-run-session", "--", "/usr/bin/python3", "tools/desktop/verify_tray.py", desktop],
        env={**env, "LANLINK_TEST_TRAY": "private"}, check=True, timeout=25,
    )
    refused = subprocess.run(
        [desktop, "--ignored", "--exact", "inbox::tests::private_receive::receive_and_revoke"],
        env=env, capture_output=True, text=True, timeout=10,
    )
    require(refused.returncode != 0 and "private Desktop fixture required" in refused.stdout
            and "0 passed; 1 failed" in refused.stdout, "missing isolation refusal")
    print("[PASS] C1b2 direct Desktop fixture refused before IPC", flush=True)
    for case in ("shared_clients", "shared_crash"):
        refused = subprocess.run(
            [desktop, "--ignored", "--exact", "inbox::tests::private_receive::" + case],
            env=env, capture_output=True, text=True, timeout=10,
        )
        require(refused.returncode != 0 and "private Desktop fixture required" in refused.stdout
                and "0 passed; 1 failed" in refused.stdout, "missing shared isolation refusal")
    print("[PASS] P03.05A2/A3 direct shared fixtures refused before IPC", flush=True)
    discovery_case = "preferences::network::tests::private_discovery::launch_and_revoke"
    refused = subprocess.run(
        [desktop, "--ignored", "--exact", discovery_case],
        env=env, capture_output=True, text=True, timeout=10,
    )
    require(refused.returncode != 0 and "private Desktop fixture required" in refused.stdout
            and "0 passed; 1 failed" in refused.stdout, "missing discovery isolation refusal")
    print("[PASS] 04B5c direct discovery fixture refused before IPC", flush=True)
    subprocess.run(
        [sys.executable, "tools/p02-04/verify-linux-isolation.py",
         "--candidate-test", DAEMON.resolve(strict=True), "--discovery-desktop", desktop],
        env=env, check=True, timeout=80,
    )
    subprocess.run(
        [sys.executable, "tools/p02-04/verify-linux-isolation.py",
         "--candidate-test", daemon, "--desktop-test", desktop],
        env=env, check=True, timeout=80,
    )

    subprocess.run(
        [sys.executable, "tools/p02-04/verify-linux-isolation.py",
         "--candidate-test", daemon, "--cli-test", CLI.resolve(strict=True)],
        env=env, check=True, timeout=80,
    )

    for mode in ("--shared-clients", "--shared-crash"):
        subprocess.run(
            [sys.executable, "tools/p02-04/verify-linux-isolation.py",
             "--candidate-test", daemon, mode, desktop, CLI.resolve(strict=True)],
            env=env, check=True, timeout=80,
        )
    subprocess.run(
        [sys.executable, "tools/p02-04/verify-linux-isolation.py",
         "--candidate-test", DAEMON.resolve(strict=True), "--foreground-cli", CLI.resolve(strict=True)],
        env=env, check=True, timeout=80,
    )
    subprocess.run(
        [sys.executable, "tools/p02-04/verify-linux-isolation.py",
         "--candidate-test", DAEMON.resolve(strict=True), "--latency-cli", CLI.resolve(strict=True)],
        env=env, check=True, timeout=80,
    )

    verify_send_timing(env)
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "p03-05"))
    from poll_comparison import compare
    desktop = verify_desktop_latency(env)
    compare(DAEMON.resolve(strict=True), CLI.resolve(strict=True), env, desktop)


def verify_desktop_latency(env):
    case = "inbox::tests::private_receive::latency::resident_latency"
    desktop = test_binary("lanlink-desktop", "--release", "--manifest-path",
                          "apps/desktop/Cargo.toml")
    require(desktop != DESKTOP.resolve(strict=True), "test executable must not be product binary")
    refused = subprocess.run([desktop, "--ignored", "--exact", case], env=env,
                             capture_output=True, text=True, timeout=10)
    require(refused.returncode != 0 and "private Desktop fixture required" in refused.stdout
            and "0 passed; 1 failed" in refused.stdout, "missing E1a isolation refusal")
    order = (10, 100) if env.get("GITHUB_EVENT_NAME") == "push" else (100, 10)
    native = case.replace("resident_latency", "native::native_latency")
    refused = subprocess.run([desktop, "--ignored", "--exact", native], env=env,
                             capture_output=True, text=True, timeout=10)
    require(refused.returncode != 0 and "private Desktop fixture required" in refused.stdout
            and "0 passed; 1 failed" in refused.stdout, "missing E1b isolation refusal")
    windows = ("native", "append", "receive", "reply", "ack", "receive-ack")
    if env.get("GITHUB_EVENT_NAME") == "push":
        windows = tuple(reversed(windows))
    for ms in (*order, *windows):
        subprocess.run(
            [sys.executable, "tools/p02-04/verify-linux-isolation.py",
             "--candidate-test", DAEMON.resolve(strict=True), "--desktop-latency",
             desktop, CLI.resolve(strict=True)],
            env=dict(env, LANLINK_E1_MS=str(ms)), check=True, timeout=110,
        )
    return desktop


def verify_send_timing(env):
    # Only the last crate gets the cfg. Keep the normal Release artifacts untouched.
    # The controller mounts a fresh /tmp before staging its binaries.
    with tempfile.TemporaryDirectory(dir=ROOT.parent, prefix="lanlink-send-timing-") as path:
        root = Path(path).resolve()
        target = root / "target"
        options = ["--locked", "--offline", "--release", "-p", "lanlink", "--bin", "lanlink",
                   "--target-dir", str(target), "--", "--cfg", "lanlink_ci_timing"]
        subprocess.run(["cargo", "clippy", *options, "-D", "warnings"], check=True, timeout=180)
        subprocess.run(["cargo", "rustc", *options], check=True, timeout=180)
        timed = (target / "release/lanlink").resolve(strict=True)
        require(not timed.samefile(CLI), "timing and product binaries must be separate")
        with_logs = dict(env, LANLINK_LOG_DIR=str(root))
        info = subprocess.check_output([CLI, "--build-info"], env=with_logs, timeout=5)
        require(info and info == subprocess.check_output(
            [timed, "--build-info"], env=with_logs, timeout=5,
        ), "timing build metadata mismatch")
        subprocess.run(
            [sys.executable, "tools/p02-04/verify-linux-isolation.py",
             "--candidate-test", DAEMON.resolve(strict=True), "--timed-cli", timed],
            env=env, check=True, timeout=80,
        )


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
            verify_build_info(root, env)
            if sys.platform == "linux":
                subprocess.run(
                    ["xvfb-run", "-a", sys.executable, "tools/desktop/verify_window.py", DESKTOP],
                    env=env, timeout=40, check=True,
                )
            cycle(root, env)
            watch_cycle(root, env, "--watch-probe")
            watch_cycle(root, env, "--live-probe")
            recovery = root / "recovery"
            recovery.mkdir(mode=0o700)
            watch_cycle(recovery, dict(env, LANLINK_LOG_DIR=str(recovery)), "--live-probe",
                        crash=True)
        if sys.platform == "linux":
            private_receive()
        code = 0
    finally:
        print(f"[END] {datetime.now(timezone.utc).isoformat()} "
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
