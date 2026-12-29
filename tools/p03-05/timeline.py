"""Validate each Linux fixture on its own monotonic time axis (nanoseconds)."""
from collections import defaultdict
from bisect import bisect_right


def require(condition, message):
    if not condition:
        raise ValueError(message)


def fields(tokens):
    for token in tokens:
        key, value = token.split("=")
        yield key, int(value)


def check(line, rows, lag):
    client, server = line.split(" TIMING ")
    c = dict(fields(client.split()[1:]))
    require((c["rows"], c["lag"]) == (rows, lag), "wrong case")
    success = c["done"] != 0
    require(c["lead"] > 0 and c["status"] > 0 and c["recv"] >= c["sent"], "client time")
    require(not success or c["done"] >= c["recv"], "incomplete client")
    e = defaultdict(list)
    checks = []
    for key, ns in fields(server.split()):
        e[key].append(ns)
        if key in ("held", "idle"):
            checks.append((key, ns))
    count = 1 + int(success)
    for key in ("open", "hard", "decode", "write"):
        require(len(e[key]) == 2, key)
    for key in ("capture", "built", "drop", "free"):
        require(len(e[key]) == count, key)
    for key in ("base", "queued", "soft"):
        require(len(e[key]) == 1, key)
    require(len(e["head"]) == int(success) and len(e["busy"]) == int(not success),
            "server/client disagreement")
    for i in range(2):
        require(e["open"][i] <= e["decode"][i] <= e["write"][i] < e["hard"][i]
                == e["open"][i] + 5_000_000_000, "frame deadline")
    for i in range(count):
        require(e["decode"][i] <= e["capture"][i] <= e["built"][i] <= e["write"][i]
                <= e["drop"][i] <= e["free"][i], "lease lifecycle")
    base, queued, soft = e["base"][0], e["queued"][0], e["soft"][0]
    require(soft == min(base + 800_000_000, e["hard"][1] - 500_000_000), "cutoff")
    require(e["write"][0] <= e["decode"][1] <= base <= queued <= e["drop"][0], "admission")
    ticks = e["tick"]
    require(ticks and ticks == sorted(set(ticks)) and checks, "missing poll")
    final_state, decision = checks[-1]
    previous = queued
    for state, when in checks:
        require(previous <= when and (state == "held" and when <= e["drop"][0]
                or state == "idle" and when >= e["free"][0]), "incorrect occupancy")
        previous = when
    require(all(t < soft and state == "held" for state, t in checks[:-1]), "missed decision")
    if success:
        require(final_state == "idle" and decision < soft
                and decision <= e["head"][0] <= e["capture"][1], "invalid grant")
    else:
        require(soft <= decision <= e["busy"][0] <= e["write"][1], "invalid refusal")

    def tick(when):
        return bisect_right(ticks, when)

    write = e["write"][1]
    build = e["built"][1] - e["capture"][1] if success else 0
    ready = e["built"][1] if success else e["busy"][0]
    residual = c["recv"] - c["sent"] - (write - e["decode"][1])
    print(f"C7 {rows}/{lag} ok={int(success)} {final_state} "
          f"round={tick(base)-tick(e['write'][0])} polls={len(checks)} "
          f"pre={base-e['decode'][1]} wait={decision-queued} "
          f"free={e['free'][0]-soft} check={decision-soft} "
          f"build={build} flush={write-ready} residual={residual} status={c['status']}")


def verify(output, reverse):
    cases = [(480, 0), (512, 0), (513, 0), (640, 250), (672, 250), (673, 250)]
    if reverse:
        cases.reverse()
    lines = [line for line in output.splitlines() if line.startswith("E3c7 rows=")]
    require(output.splitlines().count("[PASS] E3c7 native total=18") == 1, "missing marker")
    for line, (rows, lag) in zip(lines, cases * 3, strict=True):
        check(line, rows, lag)
    print("[PASS] E3c7 verified 18 server/client decisions", flush=True)
