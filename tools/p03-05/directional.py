"""Only for E3c1: outbound first, with a fresh idle period before each stream."""
import time


def matrix(event):
    cases = [(kind, policy, repeat) for repeat in range(3)
             for kind in ("desktop", "cli") for policy in (50, "activity", 10)]
    if event == "push":
        cases.reverse()
    return cases


def packet(direction, batch, index):
    if direction not in ("out", "in") or not 0 <= batch < 3 or not 0 <= index <= 10:
        raise ValueError("unexpected one-way packet")
    base = 1 + 4096 * batch
    if direction == "out":
        return base + 2 + index
    return base + 13 + index


def limits(repeat, batch):
    if repeat not in range(3) or batch not in range(3):
        raise ValueError("invalid stream position")
    return (1200 + 5 * (3 * repeat + batch)) * 10**6, (300 + 17 * batch) * 10**6


def stream(repeat, batch, operation, clock=time.monotonic_ns, sleep=time.sleep):
    idle, spacing = limits(repeat, batch)
    evidence = {}
    for direction in ("out", "in"):
        before = clock()
        sleep(idle / 1e9)
        starts = []
        for index in range(11):
            if starts:
                remaining = starts[-1] + spacing - clock()
                if remaining > 0:
                    sleep(remaining / 1e9)
            starts.append(clock())
            operation(direction, index)
        evidence[direction] = [starts[0] - before] + [b - a for a, b in zip(starts, starts[1:])]
    return evidence


def report(repeat, periods, first):
    if len(periods) != 3 or set(first) != {"in", "out"}:
        raise ValueError("missing stream evidence")
    for batch, period in enumerate(periods):
        idle, spacing = limits(repeat, batch)
        for direction in ("out", "in"):
            samples = first[direction]
            if len(samples) != 3 or any(type(v) is not int or v <= 0 for v in samples):
                raise ValueError("invalid first operation")
            times = period[direction]
            if (len(times) != 11 or any(type(v) is not int for v in times)
                    or times[0] < idle or min(times[1:]) < spacing):
                raise ValueError("invalid quiet period or operation spacing")
    return dict(repeat=repeat, first_ns=first, idle_then_gaps_ns=periods)
