"""E3c2. Invoked only by the private dual-link controller and its synthetic peer."""
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import select
import signal
import sys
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
    return f"fair-probe-{index:02}-{role:02}".encode()


def identify(data, number, index, pending):
    header = f"1:{number}:fixture:host:8388896:".encode()
    for role in pending:
        if data == header + body(index, role) + b"\0":
            return role
    fields = data.split(b":", 5)
    if len(fields) == 6 and fields[1].isdigit() and fields[4].isdigit():
        matches = [i for i in range(BURST) if fields[5] == body(index, i) + b"\0"]
        print(f"wire mismatch expected={number} actual={int(fields[1])} "
              f"flags={int(fields[4])} matches={matches} pending={sorted(pending)}",
              file=sys.stderr, flush=True)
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
    if action == "fair-open":
        index, number = divmod(value, 100)
        check(0 <= index < 8 and 4 <= number <= 18, "unexpected open group")
        roles = []
        for _ in range(2):
            if roles and not select.select([sock], [], [], 0.55)[0]:
                break
            role = identify(expect(), number, index, {0, 1}.difference(roles))
            ack(number)
            roles.append(role)
            number += 1
        return json.dumps(roles)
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
    check(result.get("accepted") is True and first <= sequence < first + count and result == {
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

def exercise(client, scope, env, processes, allowed, denied, root, launch, stopped,
             run_checked, command_line, policy, contest, desktop=None):
    target = f"{scope}/192.0.2.2:2425/616c6c6f776564/686f7374"
    subscriptions, events = {}, set()
    rows = []

    def spawn(*args):
        child = subprocess.Popen([*client, *args], env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        processes.append(child)
        return child

    def state():
        return json.loads(run_checked([*client, "textstatus", "--json"]))

    def wait_state(expected):
        deadline = time.monotonic() + 4
        while state()["state"] != expected:
            check(time.monotonic() < deadline, "text state timeout")
            time.sleep(0.02)

    def wire(command):
        return command_line(allowed, command, timeout=6)

    def witness(index):
        check(wire(f"fair-in:{index}") == "MATCH", "missing witness")
        ids = set()
        for reader in readers:
            check(select.select([reader.stdout], [], [], 4)[0], "subscriber did not progress")
            event = json.loads(reader.stdout.readline())
            data = event["data"]
            sub = event["subscription_id"]
            check(event["type"] == "text.received" and data["session"] == "1"
                  and data["packet_number"] == 2000 + index
                  and data["body"] == f"fair-in-{index}", "subscriber delivery mismatch")
            check(subscriptions.setdefault(reader, sub) == sub, "subscriber identity changed")
            ids.add(event["event_id"])
        check(len(ids) == 1 and not ids.intersection(events), "missing or replayed event")
        check(len(set(subscriptions.values())) == len(subscriptions), "subscription reused")
        events.update(ids)

    def kill(reader):
        check(reader.poll() is None, "subscriber exited early")
        reader.kill()
        check(reader.wait(timeout=3) == -signal.SIGKILL, "subscriber not reaped")
        check(not reader.stderr.read() and not reader.stdout.read(), "unexpected reader output")

    def original():
        admitted = 0
        outcomes = []
        for index in range(8):
            start = time.monotonic()
            first = (index // 2) % 2 if desktop is not None else 0
            children = [None, None]
            for role in (first, 1 - first):
                children[role] = spawn("sendtext", "--subscribe", "--stdin", "--json", "--to", target)
            for role in (index % 2, 1 - index % 2):
                children[role].stdin.write(body(index, role))
                children[role].stdin.close()
            seen = json.loads(wire(f"fair-open:{100 * index + 4 + admitted}"))
            check(sorted(seen) in ([0], [1], [0, 1]), "missing or duplicate live sender")
            ids = set()
            for role, child in enumerate(children):
                code = child.wait(timeout=4)
                if role in seen:
                    check(code == 0 and not child.stderr.read(), "live sender failed")
                    ids.add(accepted(json.loads(child.stdout.read()), admitted + 1, len(seen)))
                else:
                    check(code == 10 and not child.stdout.read()
                          and json.loads(child.stderr.read()) == {"ok": False, "error": "RESOURCE_LIMIT"},
                          "unexpected admission failure")
            check(len(ids) == len(seen), "live sequence collision")
            admitted += len(seen)
            outcomes.append(seen)
            time.sleep(max(0, 0.65 - (time.monotonic() - start)))
        return dict(admitted=admitted, refused=16 - admitted, admitted_roles=outcomes)

    def group(index):
        burst = index == ROUNDS
        count = BURST if burst else 2
        release, ack_first = (0, 0) if burst else order(index)
        children = {}
        for role in range(count):
            child = spawn("sendtext", "--subscribe", "--stdin", "--json", "--to", target)
            child.stdin.write(body(index, role))
            child.stdin.flush()
            check(select.select([child.stderr], [], [], 4)[0]
                  and child.stderr.readline() == b"PREPARED\n", "sender preparation failed")
            children[role] = child
        starts = {}
        for offset in range(count):
            role = (release + offset) % count
            starts[role] = time.monotonic_ns()
            children[role].stdin.write(b"+")
            children[role].stdin.close()
        try:
            roles, gaps = json.loads(wire(f"fair-group:{index}"))
        except Exception:
            for role, child in children.items():
                code = child.poll()
                print(f"round={index} role={role} exit={code}", flush=True)
                if code is not None:
                    diagnostic = child.stderr.read()
                    for key in (b"INTERNAL", b"RESOURCE_LIMIT", b"ACCESS_DENIED",
                                b"TIMEOUT", b"DISCONNECTED", b"INVALID_INPUT", b"logging"):
                        if key in diagnostic:
                            print("sender category", key.decode(), flush=True)
            raise
        check(sorted(roles) == list(range(count)) and len(gaps) == count
              and gaps[0] == 0 and gaps == sorted(gaps), "incorrect wire coverage")
        sequences = set()
        elapsed = [0] * count
        for offset in range(count):
            role = (ack_first + offset) % count
            child = children.pop(role)
            if not burst:
                check(child.poll() is None, "sender completed before its ACK")
                number = 4 + 3 * index + roles.index(role)
                check(wire(f"fair-ack:{number}") == "ACK", "ACK control failure")
            handle = os.pidfd_open(child.pid)
            try:
                check(select.select([handle], [], [], 4)[0], "sender completion timed out")
            finally:
                os.close(handle)
            check(child.wait(timeout=1) == 0, "sender failed")
            elapsed[role] = time.monotonic_ns() - starts[role]
            if not burst:
                check(all(p.poll() is None for p in children.values()), "unmatched sender exited")
            check(not child.stderr.read(), "sender diagnostics")
            result = json.loads(child.stdout.read())
            sequences.add(accepted(result, 1 + 2 * index, count))
        check(len(sequences) == count, "sequence collision")
        if burst:
            return dict(burst_order=roles, burst_wire_offsets_ns=gaps)
        rows.append([index, release, ack_first, *roles, gaps[1], *elapsed])

    started = time.monotonic()
    result = dict(policy=policy, start_utc=datetime.now(timezone.utc).isoformat(), exit=1)
    label = "P03.05E3c2-admission" if contest else "P03.05E3c2"
    if desktop is not None:
        label = "P03.05E3c3"
        if policy == "short50":
            label = "P03.05E3c5"
    if policy == "pages50":
        label = "P03.05E4a-pair" if contest else "P03.05E4a-prepared"
    if policy in ("multi1", "multi2"):
        label = "P03.05E4b"
    print("[START]", label, result["start_utc"], policy, flush=True)
    try:
        server = launch()
        check(wire("sample-discover:0:0") == "MATCH", "discovery failed")
        check(state() == {"ok": True, "state": "pending", "session": None}, "implicit activation")
        readers = [spawn("listentext", "--jsonl")]
        wait_state("active")
        readers.extend(spawn("listentext", "--jsonl") for _ in range(2))
        check(command_line(denied, "candidate-stimulus") == "SENT"
              and command_line(denied, "quiet") == "QUIET", "excluded traffic")
        time.sleep(0.6)
        witness(0)
        if label == "P03.05E4b":
            from multipage import exercise_pages
            result.update(exercise_pages(desktop, scope, env, processes, root, spawn, wire, target,
                                         policy == "multi2"))
        elif contest:
            result.update(original())
            if desktop is not None:
                from snapshot_contention import measure
                result.update(measure(desktop, scope, env, processes, root, spawn))
                if policy in ("queue50", "short50"):
                    check(result["admitted"] == 16 and result["both"] == 8, "queued refusal")
        else:
            paused = readers.pop()
            paused.send_signal(signal.SIGSTOP)
            deadline = time.monotonic() + 3
            while True:
                pid, status = os.waitpid(paused.pid, os.WNOHANG | os.WUNTRACED)
                if pid:
                    check(os.WIFSTOPPED(status), "subscriber did not stop")
                    break
                check(time.monotonic() < deadline, "pause deadline")
                time.sleep(0.01)
            for index in range(ROUNDS):
                if index == ROUNDS // 2:
                    kill(paused)
                    readers.append(spawn("listentext", "--jsonl"))
                    time.sleep(0.6)
                start = time.monotonic()
                group(index)
                witness(index + 1)
                time.sleep(max(0, 0.9 - (time.monotonic() - start)))
            result.update(report(rows))
            time.sleep(1.2)
            result.update(group(ROUNDS))
        check(wire("quiet") == "QUIET", "extra UDP after burst")
        check(state() == {"ok": True, "state": "active", "session": "1"}, "lost active session")
        for reader in readers:
            kill(reader)
        wait_state("closed")
        check(state()["state"] == "closed", "session reopened")
        run_checked([*client, "stop", "--json"])
        stopped(server)
        check(wire("quiet") == "QUIET", "extra UDP after shutdown")
        logs = b"".join(p.read_bytes() for p in (root / "tmp/server-logs").glob("*.log"))
        check(b"text_revoked" in logs and b"command_completed" in logs
              and not any(v in logs for v in (b"fair-in-", b"fair-probe-", b"192.0.2.",
                                              b"616c6c6f776564")), "log privacy or lifecycle")
        if policy == "multi2":
            local = b"".join(p.read_bytes() for p in Path("/tmp/server-logs").glob("*.log"))
            check(b"devices_checked" in local and b"g06-private-" not in logs + local
                  and b"fair-in-" not in local and b"fair-probe-" not in local,
                  "missing Desktop logs or leaked draft/message")
        result.update(events=len(events), readers=len(subscriptions), exit=0)
    finally:
        result.update(completed=len(rows), end_utc=datetime.now(timezone.utc).isoformat(),
                      elapsed_seconds=round(time.monotonic() - started, 3))
        print("[END]", label, json.dumps(result, sort_keys=True), flush=True)
