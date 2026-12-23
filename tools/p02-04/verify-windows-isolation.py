"""Offline three-guest Windows discovery fixture; never run on normal CI.

All control and UDP endpoints are fixed documentation-only addresses.
Private switch isolation must be independently verified by the operator.
No interface, firewall, route or VM configuration is changed by this script.
"""

import argparse
from collections import Counter
import datetime
import json
from pathlib import Path
import queue
import socket
import subprocess
import sys
import threading
import time

PORT = 2425
CONTROL = 2426
LINKS = {"allowed": "192.0.2", "excluded": "198.51.100"}
LOOPBACK = ("127.0.0.1", 8)


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def validate_inventory(rows, expected, default_route, forwarding):
    require(not default_route and not forwarding, "default route or forwarding refused")
    require(Counter(rows) == Counter(expected), "unexpected IPv4 inventory")


def windows_guard():
    # Do not print native addresses or route inventory.
    script = (
        "$ErrorActionPreference='Stop'; "
        "$rows=@(Get-NetIPAddress -AddressFamily IPv4 | "
        "ForEach-Object { [pscustomobject]@{ip=$_.IPAddress;prefix=[int]$_.PrefixLength} }); "
        "$default=@(Get-NetRoute | Where-Object { "
        "$_.DestinationPrefix -in @('0.0.0.0/0','::/0') }).Count -gt 0; "
        "$forward=@(Get-NetIPInterface | Where-Object { "
        "$_.Forwarding -eq 'Enabled' }).Count -gt 0; "
        "[pscustomobject]@{rows=$rows;default=$default;forward=$forward} | "
        "ConvertTo-Json -Depth 4 -Compress"
    )
    result = subprocess.check_output(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
        text=True, timeout=15,
    )
    data = json.loads(result)
    validate_inventory(
        [(row["ip"], row["prefix"]) for row in data["rows"]],
        [LOOPBACK, ("192.0.2.1", 24), ("198.51.100.1", 24)],
        data["default"], data["forward"],
    )


def linux_peer_guard(network):
    require(sys.platform.startswith("linux"), "Linux peer required")
    def ip(*args):
        return json.loads(subprocess.check_output(
            ["ip", "-j", *args], text=True, timeout=5
        ))
    rows = [(a["local"], a["prefixlen"]) for link in ip("-4", "address", "show")
            for a in link.get("addr_info", [])]
    default = bool(ip("-4", "route", "show", "default") or ip("-6", "route", "show", "default"))
    forwarding = Path("/proc/sys/net/ipv4/ip_forward").read_text().strip() != "0"
    validate_inventory(rows, [LOOPBACK, (network + ".2", 24)], default, forwarding)


def read_line(conn, timeout=5):
    deadline = time.monotonic() + timeout
    data = bytearray()
    while len(data) < 128:
        remaining = deadline - time.monotonic()
        require(remaining > 0, "control deadline exceeded")
        conn.settimeout(remaining)
        byte = conn.recv(1)
        require(byte, "control connection closed")
        if byte == b"\n":
            return data.decode("ascii")
        data.extend(byte)
    raise RuntimeError("oversized control line")


def write_line(conn, value):
    conn.settimeout(5)
    conn.sendall((value + "\n").encode("ascii"))


def exchange(conn, command, expected):
    write_line(conn, command)
    require(read_line(conn) == expected, "unexpected peer response")


def receive_peer(sock, network, own, timeout):
    deadline = time.monotonic() + timeout
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("peer receive deadline")
        sock.settimeout(remaining)
        data, source = sock.recvfrom(8192)
        if not (data == own and source == (network + ".2", PORT)):
            return data, source


def check_envelope(data, source, network, mode):
    fields = data.split(b":", 5)
    require(source == (network + ".1", PORT), "unexpected source/port")
    require(len(fields) == 6 and fields[0] == b"1"
            and fields[2:4] == [b"fixture", b"host"] and fields[4] == mode,
            "unexpected discovery envelope")


def peer(role):
    network = LINKS[role]
    linux_peer_guard(network)
    own = ("1:1:" + role + ":host:1:").encode("ascii")
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp, socket.socket() as listener:
        udp.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        udp.bind(("", PORT))
        listener.bind((network + ".2", CONTROL))
        listener.listen(1)
        listener.settimeout(90)
        print("[READY] private peer", role, flush=True)
        conn, source = listener.accept()
        with conn:
            require(source[0] == network + ".1", "unexpected controller")
            write_line(conn, "BOUND")
            deadline = time.monotonic() + 60
            while time.monotonic() < deadline:
                command = read_line(conn, min(10, max(0.01, deadline - time.monotonic())))
                if command == "quit":
                    return
                if command == "entry":
                    udp.sendto(own, (network + ".255", PORT))
                    write_line(conn, "SENT")
                elif command in ("announce", "answer", "exit"):
                    mode = {"announce": b"1", "answer": b"3", "exit": b"2"}[command]
                    check_envelope(*receive_peer(udp, network, own, 3), network, mode)
                    write_line(conn, "RECEIVED")
                elif command == "quiet":
                    try:
                        receive_peer(udp, network, own, 0.4)
                    except TimeoutError:
                        write_line(conn, "QUIET")
                    else:
                        raise RuntimeError("unexpected datagram on peer")
                else:
                    raise RuntimeError("invalid peer command")
            raise RuntimeError("peer overall deadline exceeded")


class Probe:
    def __init__(self, binary):
        self.process = subprocess.Popen(
            [str(binary), "--private-windows-lab"], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, text=True, bufsize=1,
        )
        self.responses = queue.Queue()
        threading.Thread(target=self.reader, daemon=True).start()

    def reader(self):
        while True:
            line = self.process.stdout.readline(256)
            self.responses.put(line.strip())
            if not line:
                return

    def call(self, command=None):
        if command is not None:
            self.process.stdin.write(command + "\n")
            self.process.stdin.flush()
        result = self.responses.get(timeout=5)
        require(result, "probe closed unexpectedly")
        return result

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=2)
        self.process.stdin.close()
        self.process.stdout.close()


def observe(probe):
    deadline = time.monotonic() + 3
    while True:
        result = probe.call("poll")
        if result == "PEERS 1 1":
            return
        require(result == "PEERS 0 0", "unexpected discovery state")
        require(time.monotonic() < deadline, "authorized peer never observed")
        time.sleep(0.02)


def controller(binary):
    require(sys.platform == "win32", "Windows controller required")
    windows_guard()
    connections = {}
    probes = []
    try:
        for role, network in LINKS.items():
            conn = socket.create_connection(
                (network + ".2", CONTROL), timeout=5, source_address=(network + ".1", 0)
            )
            connections[role] = conn
            require(read_line(conn) == "BOUND", "peer not ready")
        allowed, excluded = connections["allowed"], connections["excluded"]
        # Establish actual excluded-link UDP ingress before exclusive scoped bind.
        # No reuse and no simultaneous competing socket. This proves the baseline
        # path, not packet arrival at the restricted socket during the negative.
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as baseline:
            baseline.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            baseline.bind(("", PORT))
            baseline.settimeout(3)
            exchange(excluded, "entry", "SENT")
            data, source = baseline.recvfrom(8192)
            require(data == b"1:1:excluded:host:1:" and source == ("198.51.100.2", PORT),
                    "excluded ingress baseline failed")
        print("[PASS] excluded-link UDP baseline", flush=True)

        def start_probe():
            windows_guard()
            probe = Probe(binary)
            probes.append(probe)
            require(probe.call() == "READY", "scoped probe failed to bind")
            return probe

        first = start_probe()
        require(first.call("poll") == "PEERS 0 0", "unexpected initial peer")
        exchange(allowed, "announce", "RECEIVED")
        exchange(excluded, "quiet", "QUIET")
        exchange(excluded, "entry", "SENT")
        exchange(allowed, "entry", "SENT")
        observe(first)
        exchange(allowed, "answer", "RECEIVED")
        exchange(excluded, "quiet", "QUIET")
        require(first.call("poll") == "PEERS 1 1", "excluded peer observed")
        print("[PASS] selected ENTRY/ANSENTRY and excluded-link negative", flush=True)
        require(first.call("stop") == "STOPPED", "stop failed")
        exchange(allowed, "exit", "RECEIVED")
        exchange(excluded, "quiet", "QUIET")
        second = start_probe()
        print("[PASS] actual EXIT and immediate exclusive port rebind", flush=True)
        require(second.call("poll") == "PEERS 0 0", "unexpected new peer")
        exchange(allowed, "announce", "RECEIVED")
        require(second.call("abort") == "ABORTED", "abort failed")
        require(second.call("poll") == "REVOKED", "abort not sticky")
        exchange(allowed, "quiet", "QUIET")
        exchange(excluded, "quiet", "QUIET")
        start_probe()
        print("[PASS] explicit abort, no EXIT, sticky refusal and rebind", flush=True)
    finally:
        for probe in reversed(probes):
            probe.close()
        for conn in connections.values():
            try:
                write_line(conn, "quit")
            except OSError:
                pass
            finally:
                conn.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--private-lab", action="store_true")
    role = parser.add_mutually_exclusive_group(required=True)
    role.add_argument("--peer", choices=LINKS)
    role.add_argument("--controller", type=Path)
    args = parser.parse_args()
    require(args.private_lab, "explicit private lab confirmation required")
    start = time.monotonic()
    result = 1
    print("[START]", datetime.datetime.now(datetime.timezone.utc).isoformat(), flush=True)
    try:
        if args.peer:
            peer(args.peer)
        else:
            controller(args.controller.resolve(strict=True))
        result = 0
    finally:
        print("[END]", datetime.datetime.now(datetime.timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - start:.3f}s exit={result}", flush=True)


if __name__ == "__main__":
    main()
