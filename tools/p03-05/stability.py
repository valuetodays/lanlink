"""Hosted CI only. One Release daemon and four continuously drained native streams."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from datetime import datetime, timezone
import importlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time

from daemon_metrics import sample
from resource_review import delta, switches, trend
from stability_stats import overlap, summary

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS / "p01-04"))
sys.path.insert(0, str(TOOLS / "desktop"))


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def check_disabled(cli, desktop, root):
    env = cli.environment(root)
    desktop.invoke([str(desktop.DESKTOP), "--devices-probe"], env, 0, "DISABLED\n", timeout=10)
    desktop.invoke([str(cli.CLI), "textstatus", "--json"], env, 0,
                   '{"ok":true,"state":"disabled","session":null}\n', timeout=6)


def consume(native, sock, subscription, stop):
    first = last = native.event(sock, subscription)
    while not stop.is_set():
        current = native.event(sock, subscription)
        require(current == last + 1, "event gap or duplicate")
        last = current
    return first, last


def exercise(cli, desktop, root, child, duration, result):
    native = cli.native
    seen = set()

    def subscribe(sock):
        key = native.subscribe(sock)
        require(key and key not in seen, "repeated subscription")
        seen.add(key)
        return key

    def transient():
        start = time.monotonic()
        with native.connect() as sock:
            number = native.event(sock, subscribe(sock))
            elapsed = time.monotonic() - start
        return number, elapsed

    check_disabled(cli, desktop, root)
    transient()
    native.control("status")
    time.sleep(0.4)
    baseline = sample(child)
    stop = threading.Event()
    latencies, controls, numbers, samples = [], [], [], []
    with ExitStack() as stack, ThreadPoolExecutor(max_workers=4) as workers:
        readers = []
        try:
            for _ in range(4):
                sock = stack.enter_context(native.connect())
                readers.append(workers.submit(consume, native, sock, subscribe(sock), stop))
            start = time.monotonic()
            initial_switches = switches(child)
            first = sample(child)
            next_sample = start
            while time.monotonic() - start < duration:
                tick = time.monotonic()
                require(child.poll() is None, "daemon exited under load")
                for task in readers:
                    if task.done():
                        task.result()
                        raise RuntimeError("stream ended early")
                event_id, latency = transient()
                require(not numbers or event_id > numbers[-1], "old event replay")
                numbers.append(event_id)
                latencies.append(latency)
                before = time.monotonic()
                native.control("status")
                controls.append(time.monotonic() - before)
                if tick >= next_sample:
                    check_disabled(cli, desktop, root)
                    samples.append(sample(child))
                    next_sample += 10
                result["rounds"] = len(numbers)
                time.sleep(max(0, min(start + duration, tick + 1) - time.monotonic()))
            last = sample(child)
            switch_counts = delta(initial_switches, switches(child))
            elapsed = time.monotonic() - start
        finally:
            stop.set()
        spans = [task.result(timeout=6) for task in readers]
    require(elapsed < duration + 15, "load overran budget")
    require(len(numbers) >= (300 if duration == 600 else 30), "insufficient rounds")
    common = overlap(spans)
    require(common >= len(numbers), "insufficient continuous shared events")
    require(all(begin <= numbers[0] and end >= numbers[-1] for begin, end in spans),
            "persistent streams did not cover transient events")
    require(len(seen) == len(numbers) + 5, "unexpected subscription count")
    check_disabled(cli, desktop, root)
    transient()
    deadline = time.monotonic() + 3
    while True:
        time.sleep(0.2)
        drained = sample(child)
        if drained[0] <= baseline[0]:
            break
        require(time.monotonic() < deadline, "resources not reclaimed")
    native.control("status")
    require(last[2] >= first[2], "CPU counter regressed")
    result.update(load_seconds=round(elapsed, 3), common_events=common,
                  stream_counts=[end - begin + 1 for begin, end in spans],
                  first_event=summary(latencies), status=summary(controls),
                  resource_kind="handles" if os.name == "nt" else "fd",
                  resources=[baseline[0], max(item[0] for item in samples), drained[0]],
                  resident_kib=[baseline[1], max(item[1] for item in samples), drained[1]],
                  cpu_one_core_pct=round(100 * (last[2] - first[2]) / elapsed, 3),
                  periodic_samples=len(samples), switches=switch_counts, **trend(samples))
    native.control("stop")


def main():
    start = time.monotonic()
    result = dict(start_utc=datetime.now(timezone.utc).isoformat(), exit=1, rounds=0)
    print("[START] P03.05B1", result["start_utc"], flush=True)
    try:
        require(__debug__ and os.environ.get("GITHUB_ACTIONS") == "true"
                and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted",
                "hosted CI with assertions required")
        require(sys.argv[1:] in (["35"], ["600"]), "invalid duration")
        duration = int(sys.argv[1])
        result.update(requested_seconds=duration, commit=os.environ["GITHUB_SHA"])
        cli = importlib.import_module("verify-cli-subscriptions")
        desktop = importlib.import_module("verify_status")
        for key in list(os.environ):
            if key.startswith("LANLINK_"):
                del os.environ[key]
        with tempfile.TemporaryDirectory(prefix="lanlink-b1-") as path:
            root = Path(path)
            desktop.invoke([str(cli.CLI), "status"], cli.environment(root), 3,
                           stderr="Error: NOT_RUNNING\n", timeout=6)
            with cli.native.daemon(root, True) as child:
                exercise(cli, desktop, root, child, duration, result)
            desktop.invoke([str(cli.CLI), "status"], cli.environment(root), 3,
                           stderr="Error: NOT_RUNNING\n", timeout=6)
            logs = b"".join(p.read_bytes() for p in root.glob("*.log"))
            require(b"event=stopped" in logs and b"synthetic-fixture" not in logs
                    and str(root).encode() not in logs, "log contract")
        result["exit"] = 0
    except (AssertionError, OSError, ValueError, RuntimeError, KeyError, EOFError,
            subprocess.SubprocessError) as error:
        result["error"] = type(error).__name__
        if type(error) is RuntimeError:
            result["reason"] = str(error)
    finally:
        result.update(end_utc=datetime.now(timezone.utc).isoformat(),
                      elapsed_seconds=round(time.monotonic() - start, 3))
        print("[END] P03.05B1", json.dumps(result, sort_keys=True), flush=True)
    return result["exit"]


if __name__ == "__main__":
    sys.exit(main())
