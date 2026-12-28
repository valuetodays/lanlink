"""Numeric, body-free evidence for the resident headless conversation."""
from stability_stats import summary


def sample(line, direction, batch, index, outer_ns):
    fields = line.split(" ")
    if (len(fields) != 4 or fields[:2] != ["E1_" + direction, str(index)]
            or direction not in ("IN", "OUT")
            or type(batch) is not int or not 0 <= batch < 3
            or type(index) is not int or not 0 <= index <= 10
            or not all(value.isascii() and value.isdecimal() for value in fields[2:])):
        raise ValueError("unexpected Desktop timing marker")
    inner_ns, frame_ns = map(int, fields[2:])
    if (type(outer_ns) is not int or outer_ns <= 0
            or inner_ns <= 0 or frame_ns <= 0):
        raise ValueError("invalid Desktop timing duration")
    # Different clock origins and arm points: no cross-process subtraction.
    return [batch, index, outer_ns, inner_ns, frame_ns]


def report(received, sent):
    expected = [(batch, index) for batch in range(3) for index in range(1, 11)]
    for rows in (received, sent):
        if (len(rows) != len(expected) or
                any(len(row) != 5 or any(type(v) is not int for v in row)
                    or any(v <= 0 for v in row[2:]) for row in rows)
                or [tuple(row[:2]) for row in rows] != expected):
            raise ValueError("invalid Desktop timing sample coverage")
    result = dict(columns=["batch", "index", "outer_ns", "inner_ns", "final_frame_gap_ns"],
                  received_rows=received, sent_rows=sent, cadence_ms=100,
                  profile="release-test", observation="headless-egui-output")
    for name, rows in (("inbound", received), ("outbound", sent)):
        for field, index in (("outer", 2), ("inner", 3), ("final_frame_gap", 4)):
            result[name + "_" + field] = summary(row[index] / 1_000_000_000 for row in rows)
    return result
