"""E4e, invoked only inside the existing private Linux foreground controller."""
from datetime import datetime, timezone
import json
import os
import signal
import socket
import subprocess
import time

from fairness import check

MARKER = "[PASS] E4e retries, stale ACKs, crash, restart and terminal disconnect"


def body(number):
    return f"recovery-probe-{number}".encode()


def peer(command, sock, address):
    action, raw = command.split(":")
    number = int(raw)
    check(number in (3, 4, 5, 4099, 4100), "unexpected recovery packet")
    if action == "e4e-ack":
        sock.sendto(f"1:{8000+number}:allowed:host:33:{number}\0".encode(), address)
        return "ACK"
    check(action == "e4e-read", "invalid recovery command")
    sock.settimeout(4)
    data, source = sock.recvfrom(8192)
    expected = f"1:{number}:fixture:host:8388896:".encode() + body(number) + b"\0"
    check(source == address and data == expected, f"unexpected wire for {number}")
    return str(time.monotonic_ns())


def kill(child):
    check(child.poll() is None, "early child exit")
    child.kill()
    check(child.wait(timeout=4) == -signal.SIGKILL, "child not reaped")


def pause(child):
    child.send_signal(signal.SIGSTOP)
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        pid, status = os.waitpid(child.pid, os.WUNTRACED | os.WNOHANG)
        if pid:
            check(os.WIFSTOPPED(status), "listener exited before pause")
            return
        time.sleep(0.01)
    raise RuntimeError("listener pause timeout")


def finish(child, epoch, sequence, code):
    actual = child.wait(timeout=5)
    check(actual == code, f"sequence {sequence} exit {actual}, expected {code}")
    check(json.loads(child.stdout.read()) == {
        "accepted": True, "session": epoch, "sequence": str(sequence),
        "status": "ack_matched" if code == 0 else "outcome_unknown",
    }, "wrong terminal identity or status")
    errors = child.stderr.read()
    if code == 12:
        check(json.loads(errors) == {"ok": False, "error": "DISCONNECTED"}, "missing disconnect")
    else:
        check(not errors, "unexpected terminal diagnostic")


def exercise(client, scope, env, processes, allowed, denied, root, launch, stopped,
             run_checked, command_line):
    started = time.monotonic()
    print("[START] E4e", datetime.now(timezone.utc).isoformat(), flush=True)
    target = f"{scope}/192.0.2.2:2425/616c6c6f776564/686f7374"

    def wire(command):
        return command_line(allowed, command, timeout=5)

    def spawn(*args):
        child = subprocess.Popen([*client, *args], env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        processes.append(child)
        return child

    def state():
        return json.loads(run_checked([*client, "textstatus", "--json"]))

    def wait_state(expected):
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            result = state()
            if result["state"] == expected:
                return result["session"]
            time.sleep(0.02)
        raise RuntimeError(f"missing {expected} state")

    def activate(restart):
        server = launch()
        command = "candidate-recovered-discover" if restart else "candidate-discover"
        check(wire(command) == "CANDIDATE-DISCOVERED", "journal discovery failed")
        check(state() == {"ok": True, "state": "pending", "session": None}, "implicit activation")
        listener = spawn("listentext", "--jsonl")
        epoch = wait_state("active")
        check(listener.poll() is None and epoch.isdecimal(), "missing listener")
        return server, listener, epoch

    def send(number):
        sender = spawn("sendtext", "--subscribe", "--stdin", "--json", "--to", target)
        sender.stdin.write(body(number))
        sender.stdin.close()
        return sender

    def attempts(sender, number, count, stale=None):
        stamps = []
        for index in range(count):
            stamps.append(int(wire(f"e4e-read:{number}")))
            check(sender.poll() is None, "sender completed before terminal evidence")
            if index == 0 and stale is not None:
                check(wire(f"e4e-ack:{stale}") == "ACK", "stale ACK failed")
        gaps = [(b-a)//1000 for a, b in zip(stamps, stamps[1:])]
        check(all(gap > 0 for gap in gaps), "non-monotonic wire observation")
        print(f"E4e packet={number} attempts={count} gaps_us={gaps}", flush=True)

    def matched(number, stale, epoch, sequence):
        sender = send(number)
        attempts(sender, number, 2, stale)
        check(wire(f"e4e-ack:{number}") == "ACK", "correct ACK failed")
        finish(sender, epoch, sequence, 0)
        check(wire("quiet") == "QUIET", "extra send after ACK")

    first, paused, epoch = activate(False)
    check(epoch == "1", "unexpected initial epoch")
    pause(paused)
    healthy = spawn("listentext", "--jsonl")
    sender = send(3)
    attempts(sender, 3, 3)
    finish(sender, epoch, 1, 14)
    check(wire("quiet") == "QUIET", "extra attempt after exhaustion")
    matched(4, 3, epoch, 2)
    kill(paused)
    check(healthy.poll() is None and wait_state("active") == epoch, "lost healthy listener")
    sender = send(5)
    attempts(sender, 5, 2)
    kill(first)
    finish(sender, epoch, 3, 12)
    check(healthy.wait(timeout=4) == 12 and not healthy.stdout.read()
          and json.loads(healthy.stderr.read()) == {"ok": False, "error": "DISCONNECTED"},
          "listener did not observe crash")
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as released:
        released.bind(("", 2425))
    check(command_line(denied, "quiet") == "QUIET", "traffic on denied link")
    second, reader, current = activate(True)
    check(int(current) > int(epoch), "reused epoch")
    matched(4099, 5, current, 1)
    abandoned = send(4100)
    attempts(abandoned, 4100, 1)
    kill(abandoned)
    kill(reader)
    wait_state("closed")
    for _ in range(6):
        check(wire("quiet") == "QUIET", "retry after last consumer")
    refused = send(4100)
    check(refused.wait(timeout=4) == 4 and not refused.stdout.read()
          and json.loads(refused.stderr.read()) == {"ok": False, "error": "ACCESS_DENIED"},
          "closed session accepted a new send")
    check(state()["state"] == "closed" and wire("quiet") == "QUIET", "session reopened")
    run_checked([*client, "stop", "--json"])
    stopped(second)
    logs = b"".join(p.read_bytes() for p in (root / "tmp/server-logs").glob("*.log"))
    check(b"text_revoked" in logs and b"recovery-probe-" not in logs
          and b"192.0.2." not in logs and b"peer-fixture" not in logs, "log privacy or lifecycle")
    print(MARKER, flush=True)
    print("[END] E4e", datetime.now(timezone.utc).isoformat(),
          f"epochs={epoch},{current} elapsed={time.monotonic()-started:.3f}s", flush=True)
