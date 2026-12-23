"""Private Linux namespace fixture. No host network changes or external traffic."""

import argparse
import datetime
import json
import os
from pathlib import Path
import select
import signal
import socket
import subprocess
import sys
import time

PORT = 2425
SCRIPT = Path(__file__).resolve()


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def run(*args):
    return subprocess.check_output(args, text=True, timeout=5)


def ip(*args):
    return run("ip", *args)


def namespace():
    return os.readlink("/proc/self/ns/net")


def empty_namespace():
    links = json.loads(ip("-j", "link", "show"))
    require([link["ifname"] for link in links] == ["lo"], "not a fresh namespace")
    require(not json.loads(ip("-j", "-4", "route", "show")), "unexpected route")


def command_line(process, command=None, timeout=5):
    if command is not None:
        process.stdin.write(command + "\n")
        process.stdin.flush()
    ready, _, _ = select.select([process.stdout], [], [], timeout)
    require(ready, "fixture subprocess response timed out")
    line = process.stdout.readline().strip()
    require(line, "fixture subprocess exited without response")
    return line


def start(*args):
    return subprocess.Popen(
        args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1
    )


def cleanup(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=2)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=2)
    process.stdin.close()
    process.stdout.close()


def receive_peer(sock, network, name, timeout):
    deadline = time.monotonic() + timeout
    own = ("1:1:" + name + ":host:1:").encode()
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("peer receive deadline")
        sock.settimeout(remaining)
        data, source = sock.recvfrom(8192)
        # Linux may deliver our own directed broadcast to our wildcard socket.
        if source != (network + ".2", PORT) or data != own:
            return data, source


def peer(network, name, host_ns):
    require(namespace() != host_ns, "peer namespace not isolated")
    empty_namespace()
    print("READY", flush=True)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        for line in sys.stdin:
            command = line.strip()
            if command == "setup":
                ip("link", "set", "lo", "up")
                ip("address", "add", network + ".2/24", "broadcast", "+", "dev", "remote")
                ip("link", "set", "remote", "up")
                sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
                sock.bind(("", PORT))
                print("BOUND", flush=True)
            elif command == "entry":
                sock.sendto(
                    ("1:1:" + name + ":host:1:").encode(), (network + ".255", PORT)
                )
                print("SENT", flush=True)
            elif command in ("announce", "answer", "exit"):
                expected = {"announce": b"1", "answer": b"3", "exit": b"2"}[command]
                data, source = receive_peer(sock, network, name, 3)
                fields = data.split(b":", 5)
                require(source == (network + ".1", PORT), "unexpected egress source")
                require(
                    len(fields) == 6 and fields[0] == b"1"
                    and fields[2:4] == [b"fixture", b"host"]
                    and fields[4] == expected,
                    "unexpected discovery envelope",
                )
                print("RECEIVED", flush=True)
            elif command == "quiet":
                try:
                    receive_peer(sock, network, name, 0.4)
                except TimeoutError:
                    print("QUIET", flush=True)
                else:
                    raise RuntimeError("unexpected datagram on unselected link")
            else:
                raise RuntimeError("invalid fixture command")


def add_peer(processes, local, network, name, host_ns):
    child = start("unshare", "--net", "--", sys.executable, str(SCRIPT),
                  "--peer", network, name, host_ns)
    processes.append(child)
    require(command_line(child) == "READY", "peer did not start")
    ip("link", "add", local, "type", "veth", "peer", "name", "remote")
    ip("link", "set", "remote", "netns", str(child.pid))
    ip("address", "add", network + ".1/24", "broadcast", "+", "dev", local)
    ip("link", "set", local, "up")
    require(command_line(child, "setup") == "BOUND", "peer did not bind")
    return child


def start_probe(processes, binary, host_ns):
    probe = start(str(binary), namespace(), host_ns)
    processes.append(probe)
    require(command_line(probe) == "READY", "native discovery bind failed")
    return probe


def verify(binary, host_ns):
    require(namespace() != host_ns, "host network namespace refused")
    empty_namespace()
    processes = []
    try:
        ip("link", "set", "lo", "up")
        allowed = add_peer(processes, "chosen", "192.0.2", "allowed", host_ns)
        denied = add_peer(processes, "excluded", "198.51.100", "excluded", host_ns)
        require(not json.loads(ip("-j", "route", "show", "default")), "default route refused")
        probe = start_probe(processes, binary, host_ns)

        require(command_line(probe, "poll") == "PEERS 0 0", "unexpected initial peer")
        require(command_line(allowed, "announce") == "RECEIVED", "ENTRY not received")
        require(command_line(denied, "quiet") == "QUIET", "ENTRY leaked")
        print("[PASS] real directed ENTRY and selected source/port", flush=True)

        # Capture only the synthetic test marker, never store packet bytes.
        with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3)) as observer:
            observer.bind(("excluded", 0))
            observer.settimeout(0.2)
            require(command_line(denied, "entry") == "SENT", "negative stimulus failed")
            deadline = time.monotonic() + 3
            while True:
                require(time.monotonic() < deadline, "negative stimulus not observed")
                try:
                    frame = observer.recv(65535)
                except TimeoutError:
                    continue
                if b"1:1:excluded:host:1:" in frame:
                    break
        require(command_line(allowed, "entry") == "SENT", "positive stimulus failed")
        deadline = time.monotonic() + 3
        while True:
            result = command_line(probe, "poll")
            if result == "PEERS 1 1":
                break
            require(result == "PEERS 0 0", "unauthorized peer observed")
            require(time.monotonic() < deadline, "authorized peer not observed")
            time.sleep(0.02)
        require(command_line(allowed, "answer") == "RECEIVED", "ANSENTRY not received")
        require(command_line(denied, "quiet") == "QUIET", "unexpected excluded reply")
        require(command_line(probe, "poll") == "PEERS 1 1", "excluded peer observed")
        print("[PASS] real ingress, ANSENTRY and excluded-link negative stimulus", flush=True)

        require(command_line(probe, "stop") == "STOPPED", "graceful stop failed")
        require(command_line(allowed, "exit") == "RECEIVED", "EXIT not received")
        require(command_line(denied, "quiet") == "QUIET", "EXIT leaked")
        # Bind while the first process is still alive: proves socket release.
        next_probe = start_probe(processes, binary, host_ns)
        print("[PASS] real EXIT and immediate port rebind", flush=True)
        require(command_line(next_probe, "poll") == "PEERS 0 0", "unexpected new peer")
        require(command_line(allowed, "announce") == "RECEIVED", "new ENTRY not received")
        require(command_line(allowed, "entry") == "SENT", "new positive stimulus failed")
        deadline = time.monotonic() + 3
        while True:
            result = command_line(next_probe, "poll")
            if result == "PEERS 1 1":
                break
            require(result == "PEERS 0 0", "unexpected new peer state")
            require(time.monotonic() < deadline, "new peer not observed")
            time.sleep(0.02)
        require(command_line(allowed, "answer") == "RECEIVED", "new answer not received")
        ip("link", "set", "chosen", "down")
        require(command_line(next_probe, "poll") == "REVOKED", "topology change not revoked")
        ip("link", "set", "chosen", "up")
        require(command_line(next_probe, "poll") == "REVOKED", "revocation was not sticky")
        require(command_line(allowed, "quiet") == "QUIET", "revoked session emitted packet")
        require(command_line(denied, "quiet") == "QUIET", "revoked session leaked packet")
        start_probe(processes, binary, host_ns)
        print("[PASS] topology revocation, no implicit recovery, immediate port rebind", flush=True)
    finally:
        for process in reversed(processes):
            cleanup(process)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--peer", nargs=3)
    parser.add_argument("--inside", nargs=2)
    parser.add_argument("binary", nargs="?")
    args = parser.parse_args()
    if args.peer:
        peer(*args.peer)
    elif args.inside:
        verify(Path(args.inside[0]), args.inside[1])
    else:
        require(args.binary is not None, "compiled fixture path required")
        binary = Path(args.binary).resolve(strict=True)
        started = time.monotonic()
        result = 1
        print("[START]", datetime.datetime.now(datetime.timezone.utc).isoformat(), flush=True)
        try:
            # New user + network namespace, not sudo; no host NET_ADMIN.
            child = subprocess.Popen(
                ["unshare", "--user", "--map-root-user", "--net", "--",
                 sys.executable, str(SCRIPT), "--inside", str(binary), namespace()],
                start_new_session=True,
            )
            try:
                result = child.wait(timeout=40)
            finally:
                # All fixture subprocesses inherit this private process group.
                # Kill even if the direct child failed before cleaning up.
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.wait(timeout=5)
        finally:
            print("[END]", datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  f"elapsed={time.monotonic() - started:.3f}s exit={result}", flush=True)
        sys.exit(result)


if __name__ == "__main__":
    main()
