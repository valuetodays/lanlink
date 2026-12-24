#!/usr/bin/env python3
"""Three-phase bounded UDP scope fixture for verified disposable Linux guests."""
import contextlib
import os
import re
import select
import socket
import struct
import sys
import time
import tty
import unittest

PHASES = ("both", "x", "y")
ENDPOINTS = {
    "ax": ("lanlink0", "192.0.2.1", "192.0.2.255", "x"),
    "ay": ("lanlink1", "198.51.100.1", "198.51.100.255", "y"),
    "b": ("lanlink0", "192.0.2.2", "192.0.2.255", "x"),
    "c": ("lanlink0", "198.51.100.2", "198.51.100.255", "y"),
}
ROLES_SCOPE = {"a": ("ax", "ay"), "b": ("b",), "c": ("c",)}
PORT = 2425
COUNT = 10
# Linux UAPI IP_PKTINFO (Python versions may not export the constant).
PKTINFO = getattr(socket, "IP_PKTINFO", 8)
PKTINFO_STRUCT = struct.Struct("=I4s4s")


def require(condition, label):
    if not condition:
        raise ValueError(label)


def mode(phase, endpoint):
    require(phase in PHASES and endpoint in ENDPOINTS, "identity")
    if phase == "both":
        return "baseline"
    return "selected" if ENDPOINTS[endpoint][3] == phase else "witness"


def packet(nonce, phase, endpoint, seq):
    require(re.fullmatch(r"[0-9]+-[0-9]+", nonce) is not None and 0 <= seq < COUNT, "packet fields")
    return f"LLSCOPE1 {nonce} {phase} {mode(phase, endpoint)} {endpoint} {seq}".encode("ascii")


class Inventory:
    def __init__(self, nonce, phase, endpoint, ifindex):
        self.nonce = nonce
        self.phase = phase
        self.endpoint = endpoint
        self.ifindex = ifindex
        self.seen = {key: set() for key in ENDPOINTS}
        self.rejected = 0
        self.duplicates = 0
        self.total = 0
        self.sent = 0

    def accept(self, data, ancillary, flags, source):
        self.total += 1
        require(self.total <= 128, "receive_budget")
        try:
            require(not flags & (socket.MSG_TRUNC | socket.MSG_CTRUNC), "truncated")
            metadata = [value for level, kind, value in ancillary if level == socket.IPPROTO_IP and kind == PKTINFO]
            require(len(metadata) == 1 and len(metadata[0]) == PKTINFO_STRUCT.size, "metadata")
            index, _, destination = PKTINFO_STRUCT.unpack(metadata[0])
            require(index == self.ifindex and socket.inet_ntoa(destination) == ENDPOINTS[self.endpoint][2], "ingress")
            fields = data.decode("ascii").split(" ")
            require(len(fields) == 6 and fields[:3] == ["LLSCOPE1", self.nonce, self.phase], "packet_identity")
            sender = fields[4]
            require(sender in ENDPOINTS and source == (ENDPOINTS[sender][1], PORT), "source")
            seq = int(fields[5])
            require(data == packet(self.nonce, self.phase, sender, seq), "canonical_packet")
        except (ValueError, UnicodeError, struct.error):
            self.rejected += 1
            return
        if seq in self.seen[sender]:
            self.duplicates += 1
        self.seen[sender].add(seq)

    def verify(self):
        for endpoint, seqs in self.seen.items():
            same_link = ENDPOINTS[endpoint][3] == ENDPOINTS[self.endpoint][3]
            require(seqs == (set(range(COUNT)) if same_link else set()), "receive_inventory")
        require(self.sent == COUNT and self.rejected == 0 and self.duplicates == 0, "invalid_inventory")

    def summary(self):
        counts = " ".join(f"{endpoint}={len(self.seen[endpoint])}" for endpoint in ENDPOINTS)
        return f" tx={self.sent} {counts} rejected={self.rejected} duplicates={self.duplicates}"


class Control:
    def __init__(self, nonce, role, phase):
        self.prefix = f"LLSCOPE1 {nonce} {role} {phase} ".encode("ascii")
        self.state = "ready"
        self.buffer = b""

    def feed(self, data):
        require(data, "control_disconnected")
        self.buffer += data
        require(len(self.buffer) <= 128, "control_budget")
        if b"\n" not in self.buffer:
            return None
        line, self.buffer = self.buffer.split(b"\n", 1)
        require(not self.buffer, "extra_control")
        expected = self.prefix + (b"GO" if self.state == "ready" else b"STOP")
        require(self.state in ("ready", "sent") and line == expected, "control_order")
        self.state = "sending" if self.state == "ready" else "done"
        return self.state

    def sent(self):
        require(self.state == "sending", "send_phase")
        self.state = "sent"


def emit(nonce, role, phase, state, detail=""):
    with open("/dev/ttyS0", "w", encoding="ascii") as serial:
        serial.write(f"\nLANLINK_SCOPE_{state} role={role} nonce={nonce} phase={phase}{detail}\n")


def open_socket(stack, endpoint):
    name = ENDPOINTS[endpoint][0]
    sock = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, name.encode("ascii") + b"\0")
    require(sock.getsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, 16).rstrip(b"\0") == name.encode("ascii"), "binding")
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
    sock.setsockopt(socket.IPPROTO_IP, PKTINFO, 1)
    sock.bind(("0.0.0.0", PORT))
    sock.setblocking(False)
    return sock, socket.if_nametoindex(name)


def receive(sock, inventory):
    inventory.accept(*sock.recvmsg(256, socket.CMSG_SPACE(PKTINFO_STRUCT.size)))


def run_phase(fd, nonce, role, phase):
    control = Control(nonce, role, phase)
    with contextlib.ExitStack() as stack:
        sockets = {}
        for endpoint in ROLES_SCOPE[role]:
            sock, index = open_socket(stack, endpoint)
            sockets[sock] = Inventory(nonce, phase, endpoint, index)
        deadline = time.monotonic() + (180 if phase == "both" else 30)
        next_send = 0
        emit(nonce, role, phase, "READY")
        while control.state != "done":
            now = time.monotonic()
            require(now < deadline, "control_deadline")
            if control.state == "sending" and now >= next_send:
                for sock, inventory in sockets.items():
                    data = packet(nonce, phase, inventory.endpoint, inventory.sent)
                    require(sock.sendto(data, (ENDPOINTS[inventory.endpoint][2], PORT)) == len(data), "short_send")
                    inventory.sent += 1
                next_send = now + 0.2
                if all(i.sent == COUNT for i in sockets.values()):
                    control.sent()
                    emit(nonce, role, phase, "SENT", f" tx={COUNT * len(sockets)}")
            ready, _, _ = select.select([fd, *sockets], [], [], 0.05)
            for sock, inventory in sockets.items():
                if sock in ready:
                    receive(sock, inventory)
            if fd in ready:
                state = control.feed(os.read(fd, 128))
                if state == "sending":
                    deadline = time.monotonic() + 30
            if control.state == "done":
                for sock, inventory in sockets.items():
                    while True:
                        try:
                            receive(sock, inventory)
                        except BlockingIOError:
                            break
        for inventory in sockets.values():
            inventory.verify()
        if phase == "y":
            # The combined seed's qualified topology check runs again before final results.
            main()
        for inventory in sockets.values():
            emit(nonce, role, phase, "RESULT", " endpoint=" + inventory.endpoint + inventory.summary())


def run_scope_fixture(nonce, role):
    require(re.fullmatch(r"[0-9]+-[0-9]+", nonce) is not None and role in ROLES_SCOPE, "identity")
    fd = os.open("/dev/ttyS1", os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    try:
        tty.setraw(fd)
        for phase in PHASES:
            try:
                run_phase(fd, nonce, role, phase)
            except (OSError, ValueError) as error:
                reasons = {"identity", "binding", "receive_budget", "receive_inventory", "invalid_inventory",
                           "control_disconnected", "control_budget", "extra_control", "control_order",
                           "send_phase", "control_deadline", "short_send"}
                reason = str(error) if isinstance(error, ValueError) and str(error) in reasons else "runtime_error"
                emit(nonce, role, phase, "FAILED", " reason=" + reason)
                raise SystemExit(1)
    finally:
        os.close(fd)


class Tests(unittest.TestCase):
    def receive_fixture(self, inventory, sender, seq, phase=None, index=7, destination=None, flags=0):
        meta = PKTINFO_STRUCT.pack(index, socket.inet_aton(ENDPOINTS[inventory.endpoint][1]),
                                   socket.inet_aton(destination or ENDPOINTS[inventory.endpoint][2]))
        inventory.accept(packet("12-1", phase or inventory.phase, sender, seq),
                         [(socket.IPPROTO_IP, PKTINFO, meta)], flags, (ENDPOINTS[sender][1], PORT))

    def test_matrix(self):
        for phase in PHASES:
            for endpoint in ENDPOINTS:
                inv = Inventory("12-1", phase, endpoint, 7)
                inv.sent = COUNT
                for sender in ENDPOINTS:
                    if ENDPOINTS[sender][3] == ENDPOINTS[endpoint][3]:
                        for seq in range(COUNT):
                            self.receive_fixture(inv, sender, seq)
                inv.verify()
                foreign = next(s for s in ENDPOINTS if ENDPOINTS[s][3] != ENDPOINTS[endpoint][3])
                self.receive_fixture(inv, foreign, 0)
                with self.assertRaises(ValueError):
                    inv.verify()

    def test_metadata_identity_and_loss(self):
        inv = Inventory("12-1", "x", "ax", 7)
        self.receive_fixture(inv, "b", 0, phase="y")
        self.receive_fixture(inv, "b", 0, index=8)
        self.receive_fixture(inv, "b", 0, destination="198.51.100.255")
        self.receive_fixture(inv, "b", 0, flags=socket.MSG_TRUNC)
        meta = [(socket.IPPROTO_IP, PKTINFO, PKTINFO_STRUCT.pack(7, socket.inet_aton("192.0.2.1"),
                                                                  socket.inet_aton("192.0.2.255")))]
        inv.accept(b"LLSCOPE1 12-1 x witness b 0", meta, 0, (ENDPOINTS["b"][1], PORT))
        inv.accept(packet("12-2", "x", "b", 0), meta, 0, (ENDPOINTS["b"][1], PORT))
        inv.accept(packet("12-1", "x", "b", 0), meta, 0, (ENDPOINTS["ax"][1], PORT))
        inv.accept(packet("12-1", "x", "b", 0), meta, 0, (ENDPOINTS["b"][1], PORT + 1))
        inv.accept(packet("12-1", "x", "b", 0), [], 0, (ENDPOINTS["b"][1], PORT))
        self.assertEqual(inv.rejected, 9)
        self.receive_fixture(inv, "b", 0)
        self.receive_fixture(inv, "b", 0)
        self.assertEqual(inv.duplicates, 1)
        with self.assertRaises(ValueError):
            inv.verify()

    def test_modes_and_control(self):
        self.assertEqual(mode("both", "ax"), "baseline")
        self.assertEqual(mode("x", "ax"), "selected")
        self.assertEqual(mode("y", "ax"), "witness")
        self.assertEqual(mode("x", "ay"), "witness")
        self.assertEqual(mode("y", "ay"), "selected")
        c = Control("12-1", "a", "x")
        self.assertIsNone(c.feed(b"LLSCOPE1 12-1"))
        self.assertEqual(c.feed(b" a x GO\n"), "sending")
        c.sent()
        self.assertEqual(c.feed(b"LLSCOPE1 12-1 a x STOP\n"), "done")
        for data in (b"", b"LLSCOPE1 12-1 a y GO\n", b"LLSCOPE1 12-1 a x STOP\n",
                     b"LLSCOPE1 12-1 b x GO\n", b"LLSCOPE1 12-2 a x GO\n"):
            with self.assertRaises(ValueError):
                Control("12-1", "a", "x").feed(data)
