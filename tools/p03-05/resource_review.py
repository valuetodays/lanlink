"""Daemon-only resource windows. Linux switches refer to the thread group leader."""
import os
from pathlib import Path
from statistics import median
import time

from daemon_metrics import sample


def switches(child):
    if os.name == "nt":
        return None
    status = Path("/proc") / str(child.pid) / "status"
    fields = dict(line.split(":", 1) for line in status.read_text().splitlines() if ":" in line)
    return [int(fields[name]) for name in ("voluntary_ctxt_switches", "nonvoluntary_ctxt_switches")]


def delta(before, after):
    if before is None and after is None:
        return None
    a, b = before
    c, d = after
    if not 0 <= a <= c or not 0 <= b <= d:
        raise ValueError("invalid context switch counters")
    return [c-a, d-b]


def trend(samples):
    if len(samples) < 3 or any(min(row[:2]) <= 0 for row in samples):
        raise ValueError("missing resource samples")
    size = len(samples) // 3
    memory = [row[1] for row in samples]
    return dict(resource_samples=[row[0] for row in samples], resident_samples_kib=memory,
                early_late_kib=[median(memory[:size]), median(memory[-size:])])


class TextWindow:
    def __init__(self, child):
        self.child = child
        self.baseline = sample(child)
        self.samples = []

    def start(self):
        self.before = switches(self.child)
        self.first = sample(self.child)
        self.begin = time.monotonic()

    def record(self):
        self.samples.append(sample(self.child))

    def finish(self):
        elapsed = time.monotonic() - self.begin
        last = sample(self.child)
        cpu = last[2] - self.first[2]
        if cpu < 0 or len(self.samples) != 6 or elapsed <= 0:
            raise ValueError("incomplete text resource window")
        return dict(**trend(self.samples), load_seconds=round(elapsed, 3),
                    cpu_one_core_pct=round(cpu * 100 / elapsed, 3),
                    switches=delta(self.before, switches(self.child)),
                    baseline=list(self.baseline[:2]), warmed=list(self.first[:2]))

    def drain(self):
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            time.sleep(0.2)
            drained = sample(self.child)
            if drained[0] <= self.baseline[0]:
                return list(drained[:2])
        raise RuntimeError("text daemon descriptors not reclaimed")
