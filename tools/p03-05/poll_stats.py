"""Numeric evidence for the isolated Linux polling comparison."""
from contextlib import ExitStack
import ctypes
import os
from pathlib import Path
import select
import time

from stability_stats import summary


def idle_window(child):
    # A POSIX process clock covers user and kernel CPU of all Daemon threads.
    # Obtain the clock while the child is still owned and cannot be reaped.
    if child.poll() is not None:
        raise RuntimeError("daemon exited before idle sample")
    get_clock = ctypes.CDLL(None).clock_getcpuclockid
    get_clock.argtypes = (ctypes.c_int, ctypes.POINTER(ctypes.c_int))
    get_clock.restype = ctypes.c_int
    clock = ctypes.c_int()
    if get_clock(child.pid, ctypes.byref(clock)) != 0:
        raise RuntimeError("daemon CPU clock unavailable")

    def switches():
        lines = (Path("/proc") / str(child.pid) / "status").read_text().splitlines()
        return next(int(line.split()[1]) for line in lines
                    if line.startswith("voluntary_ctxt_switches:"))

    count = switches()
    start = time.monotonic_ns()
    cpu = time.clock_gettime_ns(clock.value)
    time.sleep(5)
    used = time.clock_gettime_ns(clock.value) - cpu
    elapsed = time.monotonic_ns() - start
    delta = switches() - count
    if child.poll() is not None:
        raise RuntimeError("daemon exited during idle sample")
    return dict(wall_ns=elapsed, cpu_ns=used, voluntary_switches=delta)


def revoke_both(listeners, revoke):
    # Wait for both exits under one deadline without subprocess.wait's backoff.
    if len(listeners) != 2 or any(child.poll() is not None for child in listeners):
        raise RuntimeError("missing live subscribers")
    with ExitStack() as stack:
        pending = set()
        for child in listeners:
            fd = os.pidfd_open(child.pid)
            stack.callback(os.close, fd)
            pending.add(fd)
        start = time.monotonic_ns()
        revoke()
        while pending:
            left = 5 - (time.monotonic_ns() - start) / 1_000_000_000
            if left <= 0:
                raise TimeoutError("subscriber disconnect deadline")
            ready = select.select(list(pending), [], [], left)[0]
            pending.difference_update(ready)
        return time.monotonic_ns() - start


def report(idle, disconnect_ns, received_ns, sent_ns):
    def valid(value, minimum=1):
        return type(value) is int and value >= minimum

    for values, count in ((disconnect_ns, 3), (received_ns, 30), (sent_ns, 30)):
        if len(values) != count or not all(valid(v) for v in values):
            raise ValueError("invalid polling sample")
    if len(idle) != 3 or any(
        not valid(w["wall_ns"], 5_000_000_000) or not valid(w["cpu_ns"], 0)
        or not valid(w["voluntary_switches"]) for w in idle
    ):
        raise ValueError("invalid idle sample")
    wall = sum(w["wall_ns"] for w in idle)
    cpu = sum(w["cpu_ns"] for w in idle)
    count = sum(w["voluntary_switches"] for w in idle)
    return dict(idle=idle, cpu_pct=round(100 * cpu / wall, 5),
                voluntary_per_second=round(count * 1_000_000_000 / wall, 2),
                disconnect_ns=disconnect_ns,
                disconnect=summary(v / 1_000_000_000 for v in disconnect_ns),
                received_ns=received_ns, sent_ns=sent_ns, subscribers=2)
