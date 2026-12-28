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


def activity_matrix(event):
    cells = matrix(event)
    cells.insert(3, ("activity", "receive-ack"))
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

    def ui_ticks():
        fields = Path(f"/proc/{pid}/task/{tid}/stat").read_text().rsplit(")", 1)[1].split()
        # Field 3 is state. Fields 14 and 15 count thread user and kernel ticks.
        return int(fields[11]) + int(fields[12])

    ticks = ui_ticks()
    before = read()
    time.sleep(5)
    after = read()
    result = {key: [b - a for a, b in zip(before[key], after[key])] for key in before}
    result["ui_ticks"] = ui_ticks() - ticks
    return result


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


def update_counts(output):
    rows = [line.split()[1:] for line in output.splitlines() if line.startswith("E3_UPDATES ")]
    if len(rows) != 1 or len(rows[0]) != 4 or not all(v.isdecimal() for v in rows[0]):
        raise ValueError("invalid update marker")
    values = list(map(int, rows[0]))
    if min(values) <= 0 or min(values[1], values[3]) < 5_000_000_000:
        raise ValueError("short update observation")
    return values


def recovery(initial, active, recovered, updates, hz):
    if (len(initial) != 3 or len(updates) != 3 or type(hz) is not int or hz <= 0
            or any(len(row) != 4 or any(type(v) is not int or v <= 0 for v in row)
                   for row in updates)):
        raise ValueError("invalid activity coverage")
    result = dict(active_daemon=resources(active), ticks_per_second=hz,
                  update_rows=updates, update_columns=["before_count", "before_ns",
                                                       "after_count", "after_ns"])
    for key in ("daemon", "desktop"):
        result["after_" + key] = resources([w[key] for w in recovered])
    for phase, group, index in (("before", initial, 0), ("after", recovered, 2)):
        ticks = [w["ui_ticks"] for w in group]
        if any(type(v) is not int or v < 0 for v in ticks):
            raise ValueError("invalid UI thread CPU")
        wall = sum(w["desktop"][0] for w in group)
        result[phase + "_ticks"] = ticks
        result[phase + "_ui_cpu_pct"] = round(100 * sum(ticks) * 1e9 / (hz * wall), 5)
        result[phase + "_updates_s"] = round(sum(r[index] for r in updates) * 1e9
                                             / sum(r[index + 1] for r in updates), 3)
    return result
