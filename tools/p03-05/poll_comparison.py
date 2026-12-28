"""Build disposable Linux Daemons for the D comparison, never package them."""
from datetime import datetime, timezone
import filecmp
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

CONTROLLER = "tools/p02-04/verify-linux-isolation.py"
INPUTS = ("apps/daemon/src/activity.rs", "apps/daemon/src/text_delivery.rs",
          "apps/daemon/src/main.rs", "apps/daemon/Cargo.toml", CONTROLLER,
          "tools/desktop/verify_status.py", "tools/p03-05/poll_comparison.py",
          "tools/p03-05/poll_stats.py", "tools/p03-05/test_poll_stats.py",
          "tools/p03-05/desktop_poll.py", "tools/p03-05/test_desktop_poll.py",
          "tools/p03-05/desktop_latency.py", "apps/desktop/src/inbox",
          "apps/daemon/src/text_delivery", "apps/daemon/src/platform")


def order(event):
    if event == "push":
        return (10, 20, 50)
    return (50, 20, 10)


def relevant(event):
    if event not in ("pull_request", "push"):
        return True
    diff = subprocess.run(["git", "diff", "--quiet", "HEAD^1", "HEAD", "--", *INPUTS],
                          timeout=15)
    if diff.returncode not in (0, 1):
        diff.check_returncode()
    return diff.returncode == 1


def compile_variants(root, original, env):
    def identity(binary):
        return subprocess.check_output([binary, "--build-info"], timeout=5, env=env)

    builds = {50: original}
    expected = identity(original)
    for ms in (20, 10, "activity"):
        target = root / str(ms)
        # Inherit checkout metadata for compilation. Only the final crate gets the cfg.
        options = ["--release", "--offline", "--locked", "-p", "lanlink-daemon",
                   "--bin", "lanlink-daemon", "--target-dir", str(target),
                   "--", "--cfg", f'lanlink_ci_poll_ms="{ms}"']
        subprocess.run(["cargo", "clippy", *options, "-D", "warnings"], check=True, timeout=180)
        subprocess.run(["cargo", "rustc", *options], check=True, timeout=180)
        binary = (target / "release/lanlink-daemon").resolve(strict=True)
        if not expected or identity(binary) != expected:
            raise RuntimeError("polling build identity mismatch")
        if any(filecmp.cmp(binary, other, shallow=False) for other in builds.values()):
            raise RuntimeError("identical polling binaries")
        builds[ms] = binary
    return builds


def compare(daemon, cli, env, desktop):
    from desktop_poll import activity_matrix
    event = os.environ.get("GITHUB_EVENT_NAME")
    if not relevant(event):
        print("[P03.05D] comparison inputs unchanged; manual Desktop run available", flush=True)
        return
    start = time.monotonic()
    code = 1
    print("[START] poll comparison", datetime.now(timezone.utc).isoformat(), flush=True)
    try:
        # The controller mounts its own /tmp. Keep all binaries outside that mount.
        with tempfile.TemporaryDirectory(dir=daemon.parent.parent, prefix="poll-") as path:
            root = Path(path)
            builds = compile_variants(root, daemon, dict(env, LANLINK_LOG_DIR=path))
            intervals = list(order(event))
            intervals.insert(2 if event == "push" else 1, "activity")
            for ms in intervals:
                print(f"[CHECK] polling interval_ms={ms}", flush=True)
                subprocess.run([sys.executable, CONTROLLER, "--candidate-test", builds[ms],
                                "--poll-cli", str(ms), cli], env=env, check=True, timeout=80)
            for ms, mode in activity_matrix(event):
                print(f"[CHECK] E3 daemon_policy={ms} mode={mode}", flush=True)
                subprocess.run([sys.executable, CONTROLLER, "--candidate-test", builds[ms],
                                "--desktop-latency", desktop, cli],
                               env=dict(env, LANLINK_E1_MS=mode, LANLINK_E3_POLL=str(ms)),
                               check=True, timeout=110)
        code = 0
    finally:
        print("[END] poll comparison", datetime.now(timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - start:.3f}s exit={code}", flush=True)
