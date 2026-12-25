"""Offline three-guest Windows discovery fixture; never run on normal CI.

All control and UDP endpoints are fixed documentation-only addresses.
Private switch isolation must be independently verified by the operator.
No interface, firewall, route or VM configuration is changed by this script.
"""

import argparse
from collections import Counter
import datetime
import json
import os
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


def check_wire(data, source, network, expected):
    require(source == (network + ".1", PORT) and data == expected,
            "unexpected native text wire datagram")


def excluded_text_datagrams():
    return (
        b"1:1:excluded:host:1:",
        b"1:701:excluded:host:288:excluded-fixture\0",
        b"1:702:excluded:host:33:102\0",
    )


def session_spec(mode):
    require(mode in ("roundtrip", "faults"), "unknown text session fixture")
    if mode == "roundtrip":
        return ("native_text_session_roundtrip_in_private_windows_lab",
                "[PASS] D2a NativeUdp session ACK retry duplicate and port release")
    return ("native_text_session_faults_in_private_windows_lab",
            "[PASS] D2b NativeUdp queue overflow late ACK and peer revocation")


def text_session_peer(udp, conn, network, own, mode):
    session_spec(mode)
    # The controller injects excluded-link traffic only after the selected
    # peer observes the first actual text, proving the scoped socket is live.
    def expect(expected, timeout=3):
        data, source = receive_peer(udp, network, own, timeout)
        check_wire(data, source, network, expected)

    def send(data):
        udp.sendto(data, (network + ".1", PORT))

    expect(b"1:100:fixture:host:1:", 20)
    udp.sendto(own, (network + ".255", PORT))
    expect(b"1:101:fixture:host:3:")
    if mode == "roundtrip":
        first = b"1:102:fixture:host:288:synthetic\0"
    else:
        first = b"1:102:fixture:host:288:timeout\0"
    expect(first)
    write_line(conn, "ACTIVE")
    require(read_line(conn, 3) == "continue", "missing excluded stimulus barrier")

    if mode == "roundtrip":
        send(b"1:200:allowed:host:33:999\0")
        expect(first, 4)
        send(b"1:202:allowed:host:33:102\0")
        for _ in range(2):
            send(b"1:201:allowed:host:288:peer-fixture\0")
        expect(b"1:103:fixture:host:33:201\0")
        quiet = 0.4
    else:
        expect(b"1:103:fixture:host:288:barrier\0")
        for number in [301, 300, *range(302, 364)]:
            send(f"1:{number}:allowed:host:32:batch\0".encode())
        overflow = b"1:364:allowed:host:288:overflow\0"
        send(overflow)
        send(b"1:500:allowed:host:33:103\0")
        expect(b"1:104:fixture:host:32:released\0")
        send(overflow)
        expect(b"1:105:fixture:host:33:364\0")
        expect(first, 4)
        expect(first, 4)
        expect(b"1:106:fixture:host:32:timed-out\0", 4)
        send(b"1:501:allowed:host:33:102\0")
        send(b"1:365:allowed:host:32:witness\0")
        expect(b"1:107:fixture:host:288:revoke\0")
        send(b"1:400:allowed:host:2:")
        send(b"1:401:allowed:host:1:")
        expect(b"1:108:fixture:host:3:")
        send(b"1:366:allowed:host:288:after-reentry\0")
        send(b"1:502:allowed:host:33:107\0")
        quiet = 2.3
    try:
        receive_peer(udp, network, own, quiet)
    except TimeoutError:
        write_line(conn, "TEXT-PASS")
    else:
        raise RuntimeError("unexpected session datagram during quiet window")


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
                elif command in ("session-roundtrip", "session-faults"):
                    require(role == "allowed", "selected peer required")
                    text_session_peer(udp, conn, network, own, command.split("-", 1)[1])
                elif command == "text-excluded":
                    require(role == "excluded", "excluded peer required")
                    for data in excluded_text_datagrams():
                        udp.sendto(data, (network + ".1", PORT))
                    write_line(conn, "SENT")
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


def text_controller(binary, allowed, excluded, mode):
    name, marker = session_spec(mode)
    windows_guard()
    # Confirm all three negative stimuli reach an unrestricted socket first.
    # Close it before creating the actual exclusive scoped session.
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as baseline:
        baseline.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        baseline.bind(("", PORT))
        baseline.settimeout(3)
        exchange(excluded, "text-excluded", "SENT")
        for expected in excluded_text_datagrams():
            data, source = baseline.recvfrom(8192)
            require(data == expected and source == ("198.51.100.2", PORT),
                    "excluded text ingress baseline failed")
    print("[PASS] D2c excluded-link text and ACK ingress baseline", flush=True)
    env = os.environ.copy()
    env["LANLINK_D2_WINDOWS_PRIVATE_LAB"] = "confirmed-three-private-guests"
    write_line(allowed, "session-" + mode)
    process = subprocess.Popen(
        [str(binary), "--exact", "discovery_session::tests::" + name,
         "--ignored", "--nocapture"],
        env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )
    try:
        require(read_line(allowed, 25) == "ACTIVE", "selected session not active")
        exchange(excluded, "text-excluded", "SENT")
        write_line(allowed, "continue")
        output, _ = process.communicate(timeout=25)
        # Do not print panic details or native inventory on an unsuccessful run.
        require(process.returncode == 0
                and "1 passed; 0 failed; 0 ignored" in output
                and marker in output, "exact Windows native session test failed")
        require(read_line(allowed) == "TEXT-PASS", "selected peer wire assertions failed")
        exchange(excluded, "quiet", "QUIET")
        print(marker, flush=True)
        print("[PASS] D2c exact Windows test 1 passed; 0 failed; 0 ignored", flush=True)
        print("[PASS] D2c selected peer wire assertions and excluded link quiet", flush=True)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=5)
        process.stdout.close()


def controller(binary, text_session=None):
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
        if text_session:
            text_controller(binary, allowed, excluded, text_session)
            return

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
    parser.add_argument("--text-session", choices=("roundtrip", "faults"))
    args = parser.parse_args()
    require(args.private_lab, "explicit private lab confirmation required")
    require(not args.text_session or args.controller, "text session mode requires controller")
    start = time.monotonic()
    result = 1
    print("[START]", datetime.datetime.now(datetime.timezone.utc).isoformat(), flush=True)
    try:
        if args.peer:
            peer(args.peer)
        else:
            controller(args.controller.resolve(strict=True), args.text_session)
        result = 0
    finally:
        print("[END]", datetime.datetime.now(datetime.timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - start:.3f}s exit={result}", flush=True)


if __name__ == "__main__":
    main()
