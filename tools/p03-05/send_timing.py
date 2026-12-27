"""Strict, payload-free decoder for the isolated Linux send timing build."""
import re

from stability_stats import summary

STAGES = ("setup", "status", "snapshot", "resolve", "subscribe", "submit", "terminal", "finish")
COLUMNS = (*STAGES, "outside")
LINE = re.compile(rb"P03\.05C" + b"".join(
    b" " + name.encode("ascii") + rb"=(0|[1-9][0-9]{0,18})" for name in STAGES
) + rb"\n")


def decode(line, elapsed_ns):
    match = LINE.fullmatch(line)
    if not match or type(elapsed_ns) is not int or elapsed_ns <= 0:
        raise ValueError("invalid send timing")
    inside = [int(field) for field in match.groups()]
    outside = elapsed_ns - sum(inside)
    if outside < 0:
        raise ValueError("send intervals exceed elapsed time")
    return [*inside, outside]


def breakdown(rows, totals_ns):
    if len(rows) != 30 or len(totals_ns) != len(rows):
        raise ValueError("incomplete timing sample")
    for row, total in zip(rows, totals_ns):
        if (len(row) != len(COLUMNS) or any(type(v) is not int or v < 0 for v in row)
                or type(total) is not int or total <= 0 or sum(row) != total):
            raise ValueError("inconsistent timing sample")

    stages = {}
    for name, values in zip(COLUMNS, zip(*rows)):
        stages[name] = dict(
            **summary(v / 1_000_000_000 for v in values),
            mean_ms=round(sum(values) / len(values) / 1_000_000, 3),
            share_pct=round(100 * sum(values) / sum(totals_ns), 3),
        )
    return dict(columns=COLUMNS, rows_ns=rows, totals_ns=totals_ns, stages=stages)
