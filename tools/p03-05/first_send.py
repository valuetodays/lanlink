"""Run fresh isolated controllers in a separate Linux job. No production flags."""
import argparse
from datetime import datetime, timezone
import filecmp
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from directional import matrix
from timeline import verify
from poll_comparison import CONTROLLER, compile_variants


def isolated_binary(root, original, env, package, cfg):
    target = root / cfg
    args = ["--release", "--locked", "--offline", "-p", package, "--bin", package,
            "--target-dir", str(target), "--", "--cfg", cfg]
    if cfg in ("lanlink_ci_snapshot_queue", "lanlink_ci_snapshot_short"):
        args.extend(["--cfg", "lanlink_ci_single_page"])
    if cfg == "lanlink_ci_snapshot_short":
        args.extend(["--cfg", "lanlink_ci_snapshot_queue"])
    for command in ("clippy", "rustc"):
        extra = ["-D", "warnings"] if command == "clippy" else []
        subprocess.run(["cargo", command, *args, *extra], check=True, timeout=180)
    binary = (target / "release" / package).resolve(strict=True)
    ids = [subprocess.check_output([path, "--build-info"], env=env, timeout=5)
           for path in (original, binary)]
    if not ids[0] or ids[0] != ids[1] or filecmp.cmp(binary, original, shallow=False):
        raise RuntimeError("isolated binary identity mismatch")
    return binary


def pressure(binary, env, policy):
    stage = "E3c4" if policy == "fifo" else "E3c5"
    started = time.monotonic()
    code = 1
    print("[START]", stage, policy, datetime.now(timezone.utc).isoformat(), flush=True)
    try:
        case = f"snapshot_tests::pressure::native_{policy}_pressure"
        result = subprocess.run([binary, "--ignored", "--exact", case, "--nocapture"],
                                env=env, stdout=subprocess.PIPE, text=True, timeout=75)
        print(result.stdout, flush=True)
        result.check_returncode()
        marker = "E3c4 native FIFO pressure" if policy == "fifo" else f"E3c5 {policy}"
        if result.stdout.count("[PASS] " + marker) != 1:
            raise RuntimeError("missing native pressure evidence")
        code = 0
    finally:
        print("[END]", stage, policy, datetime.now(timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - started:.3f}s exit={code}", flush=True)


def arrival(binary, env):
    started = time.monotonic()
    code = 1
    print("[START] E3c6", datetime.now(timezone.utc).isoformat(), flush=True)
    try:
        case = "snapshot_tests::arrival::native_arrival"
        result = subprocess.run([binary, "--ignored", "--exact", case, "--nocapture"],
                                env=env, stdout=subprocess.PIPE, text=True, timeout=75)
        print(result.stdout, flush=True)
        result.check_returncode()
        sizes = (256, 480, 512, 513, 640, 672, 673, 768)
        expected = [(size, lag) for size in sizes for lag in (0, 250)]
        if env.get("GITHUB_EVENT_NAME") == "push":
            expected.reverse()
        observed = []
        accepted = 0
        for line in result.stdout.splitlines():
            if not line.startswith("E3c6 rows="):
                continue
            parts = line.split()
            observed.append((int(parts[1].split("=")[1]), int(parts[2].split("=")[1])))
            if parts[-1].startswith("complete_us="):
                accepted += 1
            elif parts[-1] != "busy":
                raise RuntimeError("unexpected arrival outcome")
        marker = f"[PASS] E3c6 arrival accepted={accepted} total=16"
        if observed != expected or result.stdout.count(marker) != 1:
            raise RuntimeError("incomplete or out-of-order arrival evidence")
        code = 0
    finally:
        print("[END] E3c6", datetime.now(timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - started:.3f}s exit={code}", flush=True)


def pages(binary, env):
    started = time.monotonic()
    code = 1
    print("[START] E4a", datetime.now(timezone.utc).isoformat(), flush=True)
    try:
        case = "snapshot_tests::pages::native_pages"
        result = subprocess.run([binary, "--ignored", "--exact", case, "--nocapture"],
                                env=env, stdout=subprocess.PIPE, text=True, timeout=75)
        print(result.stdout, flush=True)
        result.check_returncode()
        expected = [(size, limit) for size in (32, 256, 512, 1024, 4096) for limit in (1, 2)]
        if env.get("GITHUB_EVENT_NAME") == "push":
            expected.reverse()
        observed = []
        for line in result.stdout.splitlines():
            if line.startswith("E4a rows="):
                row = dict(field.split("=") for field in line.split()[1:])
                observed.append((int(row["rows"]), int(row["pages"])))
                if abs(int(row["first_us"]) + int(row["service_us"]) - int(row["total_us"])) > 1:
                    raise RuntimeError("page timing mismatch")
        if observed != expected or result.stdout.splitlines().count("[PASS] E4a native total=10") != 1:
            raise RuntimeError("incomplete page comparison")
        code = 0
    finally:
        print("[END] E4a", datetime.now(timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - started:.3f}s exit={code}", flush=True)


def snapshot_matrix(event, single, queued, short, product):
    cases = [("stock50", single), ("queue50", queued), ("short50", short),
             ("pages50", product), ("multi1", single), ("multi2", product)]
    if event == "push":
        cases.reverse()
    return cases


def run(suite):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "desktop"))
    from verify_status import CLI, DAEMON, DESKTOP, test_binary

    env = {k: v for k, v in os.environ.items() if not k.startswith("LANLINK_")}
    event = env.get("GITHUB_EVENT_NAME")
    if suite in ("all", "snapshots"):
        native = test_binary("lanlink-daemon", "-p", "lanlink-daemon", "--release")
        order = ["stock", "fifo", "short"]
        if env.get("GITHUB_EVENT_NAME") == "push":
            order.reverse()
        for policy in order:
            pressure(native, env, policy)
        arrival(native, env)
        started = time.monotonic()
        code = 1
        print("[START] E3c7", datetime.now(timezone.utc).isoformat(), flush=True)
        try:
            case = "snapshot_tests::arrival::native_timeline"
            result = subprocess.run([native, "--ignored", "--exact", case, "--nocapture"],
                                    env=env, stdout=subprocess.PIPE, text=True, timeout=75)
            print(result.stdout, flush=True)
            result.check_returncode()
            verify(result.stdout, env.get("GITHUB_EVENT_NAME") == "push")
            code = 0
        finally:
            print("[END] E3c7", datetime.now(timezone.utc).isoformat(),
                  f"elapsed={time.monotonic() - started:.3f}s exit={code}", flush=True)
        pages(native, env)
    desktop = test_binary("lanlink-desktop", "--release", "--manifest-path",
                          "apps/desktop/Cargo.toml")
    if desktop == DESKTOP.resolve(strict=True):
        raise RuntimeError("expected isolated test executable")
    daemon = DAEMON.resolve(strict=True)
    cli = CLI.resolve(strict=True)
    if suite in ("all", "snapshots"):
        from recovery import MARKER
        result = subprocess.run([sys.executable, CONTROLLER, "--candidate-test", daemon,
                                 "--recovery-cli", cli], env=env, stdout=subprocess.PIPE,
                                text=True, timeout=80)
        print(result.stdout, flush=True)
        result.check_returncode()
        if result.stdout.splitlines().count(MARKER) != 1:
            raise RuntimeError("missing E4e recovery evidence")
        resource = subprocess.run([sys.executable, CONTROLLER, "--candidate-test", daemon,
                                   "--resource-cli", cli], env=env, stdout=subprocess.PIPE,
                                  text=True, timeout=80)
        print(resource.stdout, flush=True)
        resource.check_returncode()
        prefix = "[END] P03.05E4f "
        report, = [json.loads(line[len(prefix):]) for line in resource.stdout.splitlines()
                   if line.startswith(prefix)]
        if (report["exit"] != 0 or report["inbound_completed"] != 48
                or report["outbound_completed"] != 48 or len(report["switches"]) != 2
                or report["drained"][0] > report["baseline"][0]):
            raise RuntimeError("incomplete E4f resource evidence")
    with tempfile.TemporaryDirectory(dir=daemon.parent.parent, prefix="first-") as path:
        build_env = dict(env, LANLINK_LOG_DIR=path)
        prepared = isolated_binary(Path(path), cli, build_env, "lanlink", "lanlink_ci_prepared")
        if suite in ("all", "snapshots"):
            queued = isolated_binary(Path(path), daemon, build_env, "lanlink-daemon",
                                     "lanlink_ci_snapshot_queue")
            short = isolated_binary(Path(path), daemon, build_env, "lanlink-daemon",
                                    "lanlink_ci_snapshot_short")
            if filecmp.cmp(short, queued, shallow=False):
                raise RuntimeError("identical snapshot candidates")
            single = isolated_binary(Path(path), daemon, build_env, "lanlink-daemon",
                                     "lanlink_ci_single_page")
            comparison = snapshot_matrix(event, single, queued, short, daemon)
            for name, binary in comparison:
                subprocess.run([sys.executable, CONTROLLER, "--candidate-test", binary,
                                "--snapshot-pair", name, desktop, cli], env=env, check=True, timeout=80)
            subprocess.run([sys.executable, CONTROLLER, "--candidate-test", daemon,
                            "--fair-cli", "pages50", prepared], env=env, check=True, timeout=80)
        if suite in ("all", "streams"):
            builds = compile_variants(Path(path), daemon, build_env)
            policies = [50, "activity", 10]
            if event == "push":
                policies.reverse()
            for policy in policies:
                subprocess.run([sys.executable, CONTROLLER, "--candidate-test", builds[policy],
                                "--contest-cli", str(policy), cli], env=env, check=True, timeout=80)
                subprocess.run([sys.executable, CONTROLLER, "--candidate-test", builds[policy],
                                "--fair-cli", str(policy), prepared], env=env, check=True, timeout=80)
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
    parser = argparse.ArgumentParser()
    parser.add_argument("--suite", choices=("all", "streams", "snapshots"), default="all")
    suite = parser.parse_args().suite
    started = time.monotonic()
    code = 1
    print("[START] first_send", suite, datetime.now(timezone.utc).isoformat(), flush=True)
    try:
        run(suite)
        code = 0
    finally:
        print("[END] first_send", suite, datetime.now(timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - started:.3f}s exit={code}", flush=True)
