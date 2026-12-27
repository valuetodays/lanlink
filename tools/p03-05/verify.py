"""Offline P03 pair verification and optional disabled-only local IPC preflight."""
import argparse
from datetime import datetime, timezone
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import time
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "desktop"))
import candidate as desktop

spec = importlib.util.spec_from_file_location("discovery", HERE.parent / "p02-07" / "verify.py")
discovery = importlib.util.module_from_spec(spec)
spec.loader.exec_module(discovery)
p01 = discovery.p01
require = p01.require


def validate(pin):
    require(re.fullmatch("[0-9a-f]{40}", pin["commit"]), "commit")
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+[-+.a-zA-Z0-9]*", pin["version"]), "version")
    for key in ("product", "desktop"):
        item = pin[key]
        for field in ("run", "attempt", "artifact"):
            require(re.fullmatch("[1-9][0-9]*", item[field]), "identifier")
        require(re.fullmatch("[0-9a-f]{64}", item["sha256"]), "digest")
    require(pin["product"]["run"] != pin["desktop"]["run"], "workflow pair")
    require(pin["product"]["artifact"] != pin["desktop"]["artifact"], "artifact pair")


def paired(product_zip, desktop_zip, pin, folder, env):
    product, gui = pin["product"], pin["desktop"]
    commit, version = pin["commit"], pin["version"]
    root = folder / "product"
    p01.extract(product_zip, product["sha256"], root)
    p01.checksums(root)
    record = p01.metadata((root / "BUILD-MANIFEST.txt").read_bytes())
    for field, value in {"artifact_schema": "2", "event": "push", "git_commit": commit,
                         "git_tag": "none", "pr_head_sha": "none", "target": p01.TARGET,
                         "version": version, "run_id": product["run"],
                         "run_attempt": product["attempt"]}.items():
        require(record.get(field) == value, "product mismatch")
    expected = desktop.manifest(commit, gui["run"], gui["attempt"], "push", "none", version)
    info = desktop.identity(commit, "none", version)
    require(0 < desktop_zip.stat().st_size <= desktop.LIMIT, "Desktop size")
    binary = desktop.unpack(desktop_zip.read_bytes(), gui["sha256"], expected, info, folder / "gui")
    # Both trusted ZIP digests, file sets and manifests were checked before execution.
    p01.provenance(root, env, commit, product["run"], "push")
    desktop.inspect(binary, info)
    return root / "release" / p01.CLI, root / "release" / p01.DAEMON, binary


def preflight(programs, env, folder):
    cli, daemon, gui = programs
    with discovery.daemon_session(cli, daemon, env, folder, []):
        p01.status(cli, env)
        discovery.snapshot(cli, env, "disabled")
        require(p01.invoke(gui, env, ["--status-probe"]).splitlines() == [b"RUNNING"], "status")
        require(p01.invoke(gui, env, ["--devices-probe"]).splitlines() == [b"DISABLED"], "devices")
        require(json.loads(p01.invoke(cli, env, ["textstatus", "--json"])) ==
                {"ok": True, "state": "disabled", "session": None}, "implicit text")
        p01.error(cli, env, ["receivetext", "--timeout", "1", "--json"], 4, "ACCESS_DENIED")
        p01.status(cli, env)


def execute(args, result):
    require(platform.machine().lower() in {"amd64", "x86_64"} and
            (p01.WINDOWS or sys.platform.startswith("linux")), "platform")
    require(1 <= args.rounds <= 10, "rounds")
    require(args.preflight or args.rounds == 1, "offline only")
    if args.preflight:
        require(args.isolated_account, "isolated account required")
        if not p01.WINDOWS:
            require(os.geteuid() != 0, "ordinary user required")

    pin = json.loads((HERE / "candidate.json").read_text(encoding="utf-8"))[p01.TARGET]
    validate(pin)
    result.update(commit=pin["commit"], version=pin["version"], product_run=pin["product"]["run"],
                  desktop_run=pin["desktop"]["run"], product_artifact=pin["product"]["artifact"],
                  desktop_artifact=pin["desktop"]["artifact"], planned_rounds=args.rounds if args.preflight else 0)
    with tempfile.TemporaryDirectory(prefix="lanlink-p03-") as tmp:
        folder = Path(tmp)
        logs = folder / "logs"
        logs.mkdir()
        env = p01.environment(logs)
        result["step"] = "pair"
        programs = paired(args.product, args.desktop, pin, folder, env)
        result["pair"] = "pass"
        if args.preflight:
            result["step"] = "disabled_ipc"
            for index in range(args.rounds):
                current = folder / str(index)
                current.mkdir()
                start = time.monotonic()
                preflight(programs, env, current)
                result["round_seconds"].append(round(time.monotonic() - start, 3))
            result["disabled_ipc"] = "pass"
    result["step"] = "complete"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("product", type=Path)
    parser.add_argument("desktop", type=Path)
    parser.add_argument("--report", type=Path, help="create a new redacted JSON file")
    parser.add_argument("--preflight", action="store_true")
    parser.add_argument("--isolated-account", action="store_true")
    parser.add_argument("--rounds", type=int, default=1)
    args = parser.parse_args()
    start = time.monotonic()
    result = dict(start_utc=datetime.now(timezone.utc).isoformat(), target=p01.TARGET,
                  step="prerequisites", pair="not_run", disabled_ipc="not_run",
                  network="not_run", round_seconds=[], exit=1)
    print("[START]", result["start_utc"], flush=True)
    try:
        execute(args, result)
        result["exit"] = 0
    except (p01.Failure, KeyboardInterrupt, OSError, ValueError, KeyError, TypeError,
            zipfile.BadZipFile, subprocess.SubprocessError, RuntimeError):
        if result["step"] in ("pair", "disabled_ipc"):
            result[result["step"]] = "fail"
        else:
            result["step"] = "blocked"
    finally:
        result.update(end_utc=datetime.now(timezone.utc).isoformat(),
                      elapsed_seconds=round(time.monotonic() - start, 3))
        if args.report:
            try:
                with args.report.open("x", encoding="utf-8") as report:
                    report.write(json.dumps(result, sort_keys=True, indent=2) + "\n")
            except OSError:
                result.update(step="report_failed", exit=1)
        print("[END]", json.dumps(result, sort_keys=True), flush=True)
    return result["exit"]


if __name__ == "__main__":
    sys.exit(main())
