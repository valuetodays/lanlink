"""P02.07A fixed-candidate preflight and authorized two-host discovery sampling."""
import argparse
import contextlib
from datetime import datetime, timezone
import importlib.util
import ipaddress
import json
import math
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile

spec = importlib.util.spec_from_file_location(
    "p01_acceptance", Path(__file__).resolve().parents[1] / "p01-06" / "verify.py")
p01 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(p01)
require, report = p01.require, p01.report
COMMIT = "674c036f1f56c2e3dbd55e64c41ff1321588d099"
RUN = "51585547074"
DIGESTS = {
    "x86_64-pc-windows-msvc": "978ac8ddffc4714b410368d3f8dbdc9228d54cdadea666e0ddfe28ae0f786329",
    "x86_64-unknown-linux-gnu": "4b12d8013d263f6a6eb0f0dccc5c5103d29df8c1f82b23596b8a6fbf2d243323",
}
DEADLINE = 10.0


def alias(value):
    require(bool(re.fullmatch(r"p02-[A-Za-z0-9_.-]{1,45}", value or "")),
            "use a synthetic p02- alias")
    return value


def validate_network(args):
    require(args.authorized_lab and args.ack_plaintext, "explicit isolated-LAN authorization required")
    require(0 < (args.index or 0) <= 4294967295, "explicit interface index required")
    iface = ipaddress.IPv4Interface(args.address or "")
    peer = ipaddress.IPv4Address(args.peer_ip or "")
    require(str(iface) == args.address and 16 <= iface.network.prefixlen <= 30,
            "canonical IPv4 host/prefix required")
    for address in (iface.ip, peer):
        require(address in iface.network and address not in
                (iface.network.network_address, iface.network.broadcast_address)
                and not address.is_loopback and not address.is_multicast
                and not address.is_unspecified, "selected subnet host required")
    require(peer != iface.ip, "distinct target machine required")
    for value in (args.name, args.host, args.peer_name, args.peer_host):
        alias(value)
    require(1 <= args.samples <= 100 and 10 <= args.hold_seconds <= 1800,
            "sample/hold limits")
    return iface, peer


def matches(row, index, peer, name, host):
    return (row.get("interface_scope") == index and row.get("ipv4") == str(peer)
            and row.get("port") == 2425 and row.get("name_hex") == name.encode("ascii").hex()
            and row.get("host_hex") == host.encode("ascii").hex())


def metrics(values, attempts):
    require(0 <= len(values) <= attempts and attempts > 0, "invalid attempts")
    values = sorted(values)

    def percentile(q):
        return round(values[math.ceil(len(values) * q) - 1] * 1000, 1) if values else None

    return {"attempts": attempts, "success": len(values), "failed": attempts - len(values),
            "failure_rate": round((attempts - len(values)) / attempts, 4),
            "p50_ms": percentile(0.5), "p95_ms": percentile(0.95)}


def snapshot(cli, env, enabled, timeout=5):
    result = subprocess.run([str(cli), "users", "--json"], env=env,
                            stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)
    require(result.returncode == 0 and not result.stderr, "users query failed")
    value = json.loads(result.stdout)
    require(isinstance(value, dict) and value.get("ok") is True and value.get("discovery") == enabled
            and isinstance(value.get("peers"), list)
            and type(value.get("total")) is int
            and value["total"] == len(value["peers"]) <= 4096
            and all(isinstance(row, dict) for row in value["peers"]), "snapshot contract or discovery revoked")
    if enabled == "disabled":
        require(value["total"] == 0, "disabled snapshot not empty")
    return value["peers"]


@contextlib.contextmanager
def daemon_session(cli, daemon, env, folder, flags):
    p01.absent(cli, env)
    with p01.owned_child(daemon, env, ["--foreground", *flags], folder, "daemon") as owned:
        child, out, _ = owned
        p01.ready(child, out)
        try:
            yield
        finally:
            # Only the confirmed READY process we created, on the exclusive account.
            require(child.poll() is None, "owned daemon exited unexpectedly")
            p01.stop(cli, env)
            require(child.wait(timeout=10) == 0, "owned daemon stop failed")
    p01.absent(cli, env)


def discover_flags(args, name):
    return ["--discover", str(args.index), args.address, name, args.host, "--ack-plaintext"]


def sample(cli, daemon, env, folder, args, peer):
    successes = []
    for number in range(1, args.samples + 1):
        started = time.monotonic()
        found = None
        name = f"{args.name}-{number:02d}"
        with daemon_session(cli, daemon, env, folder, discover_flags(args, name)):
            while time.monotonic() - started < DEADLINE:
                rows = snapshot(cli, env, "enabled")
                elapsed = time.monotonic() - started
                if elapsed <= DEADLINE and any(
                    matches(row, args.index, peer, args.peer_name, args.peer_host)
                    and row.get("state") == "online" for row in rows
                ):
                    found = elapsed
                    break
                time.sleep(0.15)
            # Give the other host a bounded opportunity to observe the online state.
            time.sleep(0.8)
        if found is not None:
            successes.append(found)
        report(json.dumps({"sample": number, "observed": found is not None,
                           "elapsed_ms": round(found * 1000, 1) if found is not None else None}))
        time.sleep(0.3)
    report("summary=" + json.dumps(metrics(successes, args.samples), sort_keys=True))
    require(len(successes) == args.samples, "one or more discovery samples failed")


def hold(cli, daemon, env, folder, args, peer):
    online, offline = set(), set()
    names = {f"{args.peer_name}-{i:02d}": i for i in range(1, args.samples + 1)}
    deadline = time.monotonic() + args.hold_seconds
    with daemon_session(cli, daemon, env, folder, discover_flags(args, args.name)):
        snapshot(cli, env, "enabled")
        report("[READY] hold; start sample on the other machine")
        while time.monotonic() < deadline:
            rows = snapshot(cli, env, "enabled")
            for row in rows:
                for name, number in names.items():
                    if matches(row, args.index, peer, name, args.peer_host):
                        state = row.get("state")
                        if state == "online" and number not in online:
                            online.add(number)
                            report(f"sample={number} observed=online")
                        if state == "offline" and number not in offline:
                            offline.add(number)
                            report(f"sample={number} observed=offline")
            if len(online) == len(offline) == args.samples:
                break
            time.sleep(0.2)
    report(f"hold_summary=online:{len(online)},offline:{len(offline)},expected:{args.samples}")
    require(len(online) == len(offline) == args.samples, "hold observations incomplete")


def execute(args):
    require(platform.machine().lower() in {"amd64", "x86_64"} and
            (p01.WINDOWS or sys.platform.startswith("linux")), "Windows/Linux x64 required")
    require(args.isolated_account, "exclusive ordinary test account required")
    network = None
    if args.role != "preflight":
        require(not args.ci_extracted and os.environ.get("GITHUB_ACTIONS") != "true",
                "real LAN roles prohibited in ordinary CI")
        if not p01.WINDOWS:
            require(os.geteuid() != 0, "do not run real LAN roles as root")
        network = validate_network(args)
    with tempfile.TemporaryDirectory(prefix="lanlink-p02-07-") as tmp:
        folder = Path(tmp)
        root = folder / "artifact"
        root.mkdir()
        if args.ci_extracted:
            require(args.role == "preflight" and os.environ.get("GITHUB_ACTIONS") == "true"
                    and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted", "CI preflight only")
            commit, run, event = (os.environ[key] for key in
                                  ("GITHUB_SHA", "GITHUB_RUN_ID", "GITHUB_EVENT_NAME"))
            for name in p01.FILES:
                source = args.artifact / name
                require(source.is_file() and not source.is_symlink()
                        and source.stat().st_size <= p01.MAX_BYTES, "CI file invalid")
                destination = root / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, destination)
            report("[INFO] CI-only extracted input; preceding ZIP gate required")
        else:
            commit, run, event = COMMIT, RUN, "push"
            p01.extract(args.artifact, DIGESTS[p01.TARGET], root)
        report(f"commit={commit} run={run} target={p01.TARGET} role={args.role}")
        report(f"os={platform.system()} {platform.release()} python={platform.python_version()}")
        p01.checksums(root)
        logs = folder / "logs"
        logs.mkdir()
        env = p01.environment(logs)
        p01.provenance(root, env, commit, run, event)
        cli, daemon = root / "release" / p01.CLI, root / "release" / p01.DAEMON
        with daemon_session(cli, daemon, env, folder, []):
            snapshot(cli, env, "disabled")
        report("[PASS] local preflight, default disabled, owned stop and absence")
        if args.role == "sample":
            sample(cli, daemon, env, folder, args, network[1])
        if args.role == "hold":
            hold(cli, daemon, env, folder, args, network[1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("--role", choices=("preflight", "hold", "sample"), default="preflight")
    parser.add_argument("--isolated-account", action="store_true")
    parser.add_argument("--ci-extracted", action="store_true")
    parser.add_argument("--authorized-lab", action="store_true")
    parser.add_argument("--ack-plaintext", action="store_true")
    parser.add_argument("--index", type=int)
    parser.add_argument("--address")
    parser.add_argument("--name")
    parser.add_argument("--host", default="p02-lab")
    parser.add_argument("--peer-ip")
    parser.add_argument("--peer-name")
    parser.add_argument("--peer-host", default="p02-lab")
    parser.add_argument("--samples", type=int, default=30)
    parser.add_argument("--hold-seconds", type=int, default=900)
    args = parser.parse_args()
    started = time.monotonic()
    rc = 1
    report("[START] " + datetime.now(timezone.utc).isoformat())
    try:
        execute(args)
        rc = 0
    except (p01.Failure, KeyboardInterrupt, OSError, ValueError, KeyError,
            zipfile.BadZipFile, subprocess.SubprocessError) as error:
        # Never echo addresses, aliases, paths, or raw IPC data from failures.
        report("[FAIL] " + (str(error) if isinstance(error, p01.Failure)
                           else type(error).__name__ + " (details omitted)"))
    finally:
        report(f"[END] {datetime.now(timezone.utc).isoformat()} elapsed={time.monotonic()-started:.3f}s exit={rc}")
    return rc


if __name__ == "__main__":
    sys.exit(main())
