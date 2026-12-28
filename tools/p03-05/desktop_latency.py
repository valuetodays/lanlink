"""Numeric, body-free evidence for the resident headless conversation."""
from stability_stats import summary


def sample(line, direction, batch, index, outer_ns):
    fields = line.split(" ")
    if (len(fields) != 10 or fields[:2] != ["E1_" + direction, str(index)]
            or direction not in ("IN", "OUT")
            or type(batch) is not int or not 0 <= batch < 3
            or type(index) is not int or not 0 <= index <= 10
            or not all(value.isascii() and value.isdecimal() for value in fields[2:])):
        raise ValueError("unexpected Desktop timing marker")
    inner_ns, frame_ns, *marks = map(int, fields[2:])
    if (type(outer_ns) is not int or outer_ns <= 0
            or inner_ns <= 0 or frame_ns <= 0):
        raise ValueError("invalid Desktop timing duration")
    # Different clock origins and arm points: no cross-process subtraction.
    row = [batch, index, outer_ns, inner_ns, frame_ns, *marks]
    validate(row, direction)
    return row


def validate(row, direction):
    if len(row) != 11 or any(type(v) is not int or v < 0 for v in row):
        raise ValueError("invalid timing row")
    _, _, outer, total, gap, submit, enter, reply, post, model, missed = row
    if min(outer, total, gap, post) <= 0 or not post <= model <= total:
        raise ValueError("invalid event chronology")
    if direction == "IN":
        if submit or enter or reply:
            raise ValueError("unexpected inbound submission")
    elif not (0 < submit <= enter <= reply <= model and enter <= post):
        raise ValueError("invalid submission chronology")


def report(received, sent, cadence):
    if cadence is not None and (type(cadence) is not int or cadence not in (10, 100)):
        raise ValueError("invalid cadence")
    expected = [(batch, index) for batch in range(3) for index in range(1, 11)]
    for direction, rows in (("IN", received), ("OUT", sent)):
        for row in rows:
            validate(row, direction)
        if [tuple(row[:2]) for row in rows] != expected:
            raise ValueError("invalid Desktop timing sample coverage")
    result = dict(columns=["batch", "index", "outer_ns", "inner_ns", "final_frame_gap_ns",
                           "submit_ns", "enter_ns", "reply_ns", "post_ns", "model_ns",
                           "missed_frames"],
                  received_rows=received, sent_rows=sent, cadence_ms=cadence,
                  profile="release-test", observation="headless-egui-output")
    if cadence is None:
        result["observation"] = "native-xvfb-update-clip"
        result["columns"][4] = "final_update_gap_ns"
        result["columns"][10] = "missed_updates"
    for name, rows in (("inbound", received), ("outbound", sent)):
        for field, index in (("outer", 2), ("inner", 3), ("final_frame_gap", 4)):
            result[name + "_" + field] = summary(row[index] / 1_000_000_000 for row in rows)
        stages = dict(post=lambda r: r[8], model=lambda r: r[9],
                      ready_to_model=lambda r: r[9] - max(r[7], r[8]),
                      model_to_output=lambda r: r[3] - r[9])
        if name == "outbound":
            stages.update(dispatch=lambda r: r[5], worker=lambda r: r[6] - r[5],
                          ipc=lambda r: r[7] - r[6])
        for field, value in stages.items():
            result[name + "_" + field] = summary(value(r) / 1_000_000_000 for r in rows)
        result[name + "_delayed_rows"] = sum(r[10] > 0 for r in rows)
    if cadence is None:
        for name in ("inbound", "outbound"):
            result[name + "_final_update_gap"] = result.pop(name + "_final_frame_gap")
            result[name + "_model_to_visible_update"] = result.pop(name + "_model_to_output")
    return result
