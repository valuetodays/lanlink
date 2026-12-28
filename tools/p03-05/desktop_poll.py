"""E3a: fixed poll intervals, staggered peer stimuli and paired idle windows."""
import ctypes
import os
from pathlib import Path
import time

from stability_stats import summary


def matrix(event):
    cells = [(ms, mode) for ms in (50, 10) for mode in ("native", "receive", "receive-ack")]
    if event == "push":
        cells.reverse()
    return cells


def offset_ms(batch, index):
    if not 0 <= batch < 3 or not 1 <= index <= 10:
        raise ValueError("invalid stimulus position")
    return ((index - 1) * 7 + batch * 3) % 10 * 5


def delay(batch, index):
    target = offset_ms(batch, index)
    start = time.monotonic_ns()
    if target:
        time.sleep(target / 1000)
    return time.monotonic_ns() - start


def snapshot(pid, tid):
    get_clock = ctypes.CDLL(None).clock_getcpuclockid
    get_clock.argtypes = (ctypes.c_int, ctypes.POINTER(ctypes.c_int))
    get_clock.restype = ctypes.c_int
    clock = ctypes.c_int()
    if get_clock(pid, ctypes.byref(clock)) != 0:
        raise RuntimeError("process CPU clock unavailable")
    status = Path(f"/proc/{pid}/task/{tid}/status").read_text()
    switches = next(int(line.split()[1]) for line in status.splitlines()
                    if line.startswith("voluntary_ctxt_switches:"))
    return time.monotonic_ns(), time.clock_gettime_ns(clock.value), switches


def idle_pair(server, child, desktop, prefix):
    markers = [line.split() for line in prefix.splitlines() if line.startswith("E3_THREAD ")]
    if len(markers) != 1 or len(markers[0]) != 3:
        raise RuntimeError("missing unique window thread")
    pid, tid = map(int, markers[0][1:])
    if (pid <= 0 or tid <= 0 or os.getpgid(pid) != os.getpgrp()
            or not Path(f"/proc/{pid}/exe").samefile(desktop)):
        raise RuntimeError("unexpected Desktop process")

    def read():
        if server.poll() is not None or child.poll() is not None:
            raise RuntimeError("idle subject exited")
        return {"daemon": snapshot(server.pid, server.pid), "desktop": snapshot(pid, tid)}

    before = read()
    time.sleep(5)
    after = read()
    return {key: [b - a for a, b in zip(before[key], after[key])] for key in before}


def resources(windows):
    if len(windows) != 3:
        raise ValueError("missing idle window")
    for row in windows:
        if (len(row) != 3 or any(type(v) is not int or v < 0 for v in row)
                or row[0] < 5_000_000_000 or not row[2]):
            raise ValueError("invalid idle counters")
    wall, cpu, switches = map(sum, zip(*windows))
    return dict(windows=windows, cpu_pct=round(100 * cpu / wall, 5),
                voluntary_per_second=round(switches * 1e9 / wall, 2))


def evidence(windows, waits, first, rows):
    positions = [(b, i) for b in range(3) for i in range(1, 11)]
    if (len(waits) != 30 or [tuple(r[:2]) for r in rows] != positions
            or [tuple(r[:2]) for r in first] != [(b, 0) for b in range(3)]):
        raise ValueError("incomplete phase samples")
    for row, wait in zip(rows, waits):
        if (type(wait) is not int or wait < offset_ms(*row[:2]) * 1_000_000
                or wait >= row[8] or row[8] > row[3]):
            raise ValueError("invalid phase timing")
    result = {key: resources([w[key] for w in windows]) for key in ("daemon", "desktop")}
    result.update(hold_ns=waits, first_inbound_rows=first,
                  idle_columns=["wall_ns", "cpu_ns", "voluntary_switches"])
    for name, column in (("adjusted_post", 8), ("adjusted_inner", 3)):
        result[name] = summary((r[column] - w) / 1e9 for r, w in zip(rows, waits))
    return result
