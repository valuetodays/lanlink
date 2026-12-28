"""Run fresh isolated controllers in a separate Linux job. No production flags."""
from datetime import datetime, timezone
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from directional import matrix
from poll_comparison import CONTROLLER, compile_variants


def run():
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "desktop"))
    from verify_status import CLI, DAEMON, DESKTOP, test_binary

    env = {k: v for k, v in os.environ.items() if not k.startswith("LANLINK_")}
    desktop = test_binary("lanlink-desktop", "--release", "--manifest-path",
                          "apps/desktop/Cargo.toml")
    if desktop == DESKTOP.resolve(strict=True):
        raise RuntimeError("expected isolated test executable")
    daemon = DAEMON.resolve(strict=True)
    cli = CLI.resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=daemon.parent.parent, prefix="first-") as path:
        builds = compile_variants(Path(path), daemon, dict(env, LANLINK_LOG_DIR=path))
        event = env.get("GITHUB_EVENT_NAME")
        policies = [50, "activity", 10]
        if event == "push":
            policies.reverse()
        for policy in policies:
            subprocess.run([sys.executable, CONTROLLER, "--candidate-test", builds[policy],
                            "--fair-cli", str(policy), cli], env=env, check=True, timeout=80)
        for kind, policy, repeat in matrix(event):
            print(f"[CHECK] E3c1 {kind} policy={policy} repeat={repeat}", flush=True)
            options = dict(env, LANLINK_E3_FIRST=str(repeat))
            args = [sys.executable, CONTROLLER, "--candidate-test", builds[policy]]
            if kind == "desktop":
                options.update(LANLINK_E1_MS="receive-ack", LANLINK_E3_POLL=str(policy))
                args.extend(["--desktop-latency", desktop, cli])
            else:
                args.extend(["--poll-cli", str(policy), cli])
            subprocess.run(args, env=options, check=True, timeout=80)


if __name__ == "__main__":
    started = time.monotonic()
    code = 1
    print("[START] E3c1+E3c2", datetime.now(timezone.utc).isoformat(), flush=True)
    try:
        run()
        code = 0
    finally:
        print("[END] E3c1+E3c2", datetime.now(timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - started:.3f}s exit={code}", flush=True)
