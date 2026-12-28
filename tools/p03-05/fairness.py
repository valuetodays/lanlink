"""E3c2. Invoked only by the private dual-link controller and its synthetic peer."""
from datetime import datetime, timezone
import json
import os
import select
import signal
import subprocess
import time

from stability_stats import summary

ROUNDS = 20
BURST = 6


def check(value, reason):
    if not value:
        raise RuntimeError(reason)


def order(index):
    check(0 <= index < ROUNDS, "unexpected round")
    return index % 2, (index // 2) % 2


def body(index, role):
    return f"fair-probe-{index}-{role}".encode()


def identify(data, number, index, pending):
    header = f"1:{number}:fixture:host:8388896:".encode()
    for role in pending:
        if data == header + body(index, role) + b"\0":
            return role
    raise RuntimeError("wrong packet number, sender, flags or payload")


def peer(command, sock, address, receive):
    action, value = command.split(":")
    value = int(value)

    def expect():
        data, source = receive()
        check(source == address, "unexpected peer endpoint")
        return data

    def ack(number):
        sock.sendto(f"1:{3000 + number}:allowed:host:33:{number}\0".encode(), address)

    if action == "fair-in":
        check(0 <= value <= ROUNDS, "bad witness")
        original = 2000 + value
        wire = f"1:{original}:allowed:host:288:fair-in-{value}\0".encode()
        sock.sendto(wire, address)
        expected = f"1:{3 + 3 * value}:fixture:host:33:{original}\0".encode()
        check(expect() == expected, "witness ACK mismatch")
        return "MATCH"
    if action == "fair-ack":
        check(4 <= value < 64 and value % 3, "invalid pair ACK")
        ack(value)
        return "ACK"
    check(action == "fair-group" and 0 <= value <= ROUNDS, "invalid group")
    burst = value == ROUNDS
    pending = set(range(BURST if burst else 2))
    roles, observed = [], []
    for offset in range(len(pending)):
        number = 4 + 3 * value + offset
        data = expect()
        observed.append(time.monotonic_ns())
        role = identify(data, number, value, pending)
        pending.remove(role)
        roles.append(role)
        if burst:
            ack(number)
    return json.dumps([roles, [v - observed[0] for v in observed]])


def accepted(result, first, count):
    sequence = int(result["sequence"])
    check(first <= sequence < first + count and result == {
        "accepted": True, "session": "1", "sequence": str(sequence), "status": "ack_matched",
    }, "incorrect terminal result")
    return sequence


def report(rows):
    check(len(rows) == ROUNDS, "missing competition rounds")
    for index, row in enumerate(rows):
        launch, first_ack = order(index)
        check(row[:3] == [index, launch, first_ack] and len(row) == 8
              and sorted(row[3:5]) == [0, 1] and row[5] >= 0
              and all(type(v) is int and v > 0 for v in row[6:]), "invalid pair evidence")
    return dict(columns=["round", "release_first", "ack_first", "wire_first", "wire_second",
                         "wire_gap_ns", "a_ns", "b_ns"], rows=rows,
                reverse_acks=sum(r[2] != r[3] for r in rows),
                wire_first_a=sum(r[3] == 0 for r in rows),
                a=summary(r[6] / 1e9 for r in rows), b=summary(r[7] / 1e9 for r in rows))
