#!/usr/bin/env python3
"""Bounded UDP broadcast fixture for the disposable isolated Ubuntu guests."""
import os
from pathlib import Path
import re
import select
import socket
import sys
import time
import tty
import unittest

ADDRESSES = {"a": "192.0.2.11", "b": "192.0.2.12", "c": "192.0.2.13"}
PORT = 2425
COUNT = 10
DESTINATION = ("192.0.2.255", PORT)


def require(condition, label):
    if not condition:
        raise ValueError(label)


def packet(nonce, role, seq):
    require(re.fullmatch(r"[0-9]+-[0-9]+", nonce) is not None, "nonce")
    require(role in ADDRESSES and 0 <= seq < COUNT, "packet fields")
    return f"LLUDP1 {nonce} {role} {seq}".encode("ascii")


class Inventory:
    def __init__(self, nonce, role):
        self.nonce = nonce
        self.role = role
        self.seen = {key: set() for key in ADDRESSES}
        self.rejected = 0
        self.duplicates = 0
        self.total = 0

    def accept(self, data, source):
        self.total += 1
        require(self.total <= 128, "receive budget")
        try:
            fields = data.decode("ascii").split(" ")
            require(len(fields) == 4 and fields[0] == "LLUDP1" and fields[1] == self.nonce, "packet identity")
            role = fields[2]
            require(role in ADDRESSES and source == (ADDRESSES[role], PORT), "source")
            seq = int(fields[3])
            require(data == packet(self.nonce, role, seq), "canonical packet")
        except (ValueError, UnicodeError):
            self.rejected += 1
            return
        if seq in self.seen[role]:
            self.duplicates += 1
        self.seen[role].add(seq)

    def verify(self):
        expected = {"a", "b"} if self.role in ("a", "b") else {"c"}
        for role, seqs in self.seen.items():
            require(seqs == (set(range(COUNT)) if role in expected else set()), "receive inventory")
        require(self.rejected == 0 and self.duplicates == 0, "invalid or duplicate datagram")

    def summary(self):
        return " ".join(f"{role}={len(self.seen[role])}" for role in ADDRESSES)


class Control:
    """One strict GO followed by one strict STOP, matching the run and role."""
    def __init__(self, nonce, role):
        self.prefix = f"LLUDP1 {nonce} {role} ".encode("ascii")
        self.state = "ready"
        self.buffer = b""

    def feed(self, data):
        require(data, "control disconnected")
        self.buffer += data
        require(len(self.buffer) <= 128, "control budget")
        if b"\n" not in self.buffer:
            return None
        line, self.buffer = self.buffer.split(b"\n", 1)
        require(not self.buffer, "unexpected extra control bytes")
        expected = self.prefix + (b"GO" if self.state == "ready" else b"STOP")
        require(self.state in ("ready", "sent") and line == expected, "control order")
        self.state = "sending" if self.state == "ready" else "done"
        return self.state

    def sent(self):
        require(self.state == "sending", "send phase")
        self.state = "sent"


def emit(nonce, role, phase, detail=""):
    with open("/dev/ttyS0", "w", encoding="ascii") as serial:
        serial.write(f"\nLANLINK_UDP_{phase} role={role} nonce={nonce}{detail}\n")


def udp_run(nonce, role):
    require(re.fullmatch(r"[0-9]+-[0-9]+", nonce) is not None and role in ADDRESSES, "fixture identity")
    for path in ("/proc/sys/net/ipv4/ip_forward", "/proc/sys/net/ipv6/conf/all/forwarding"):
        require(Path(path).read_text().strip() == "0", "forwarding enabled")
    control = Control(nonce, role)
    inventory = Inventory(nonce, role)
    fd = os.open("/dev/ttyS1", os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    sent = 0
    try:
        tty.setraw(fd)
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, b"lanlink0\0")
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
            sock.bind(("0.0.0.0", PORT))
            sock.setblocking(False)
            deadline = time.monotonic() + 180
            next_send = 0
            emit(nonce, role, "READY")
            while control.state != "done":
                now = time.monotonic()
                require(now < deadline, "control deadline")
                if control.state == "sending" and now >= next_send:
                    data = packet(nonce, role, sent)
                    require(sock.sendto(data, DESTINATION) == len(data), "short send")
                    sent += 1
                    next_send = now + 0.2
                    if sent == COUNT:
                        control.sent()
                        emit(nonce, role, "SENT", f" tx={sent}")
                ready, _, _ = select.select([fd, sock], [], [], 0.05)
                # Drain an available datagram before handling STOP.
                if sock in ready:
                    inventory.accept(*sock.recvfrom(256))
                if fd in ready:
                    state = control.feed(os.read(fd, 128))
                    if state == "sending":
                        deadline = time.monotonic() + 30
                if control.state == "done":
                    # Nonblocking final drain remains bounded by Inventory.total.
                    while True:
                        try:
                            inventory.accept(*sock.recvfrom(256))
                        except BlockingIOError:
                            break
            emit(nonce, role, "RESULT", f" tx={sent} {inventory.summary()} rejected={inventory.rejected} duplicates={inventory.duplicates}")
            require(sent == COUNT, "send inventory")
            inventory.verify()
    finally:
        os.close(fd)


def run_udp_fixture(nonce, role):
    try:
        udp_run(nonce, role)
    except (OSError, ValueError):
        emit(nonce, role, "FAILED")
        raise SystemExit(1)


class Tests(unittest.TestCase):
    def test_positive_and_negative(self):
        for role in ADDRESSES:
            inv = Inventory("12-1", role)
            peers = ("a", "b") if role != "c" else ("c",)
            for peer in peers:
                for seq in range(COUNT):
                    inv.accept(packet("12-1", peer, seq), (ADDRESSES[peer], PORT))
            inv.verify()
            bad = "c" if role != "c" else "a"
            inv.accept(packet("12-1", bad, 0), (ADDRESSES[bad], PORT))
            with self.assertRaises(ValueError):
                inv.verify()

    def test_rejections_and_missing(self):
        inv = Inventory("12-1", "a")
        for data, source in [(packet("13-1", "a", 0), (ADDRESSES["a"], PORT)),
                             (packet("12-1", "b", 0), (ADDRESSES["a"], PORT)),
                             (b"LLUDP1 12-1 a 10", (ADDRESSES["a"], PORT)),
                             (b"LLUDP1 12-1 a 01", (ADDRESSES["a"], PORT)),
                             (packet("12-1", "a", 0), (ADDRESSES["a"], PORT + 1))]:
            inv.accept(data, source)
        self.assertEqual(inv.rejected, 5)
        inv.accept(packet("12-1", "a", 0), (ADDRESSES["a"], PORT))
        inv.accept(packet("12-1", "a", 0), (ADDRESSES["a"], PORT))
        self.assertEqual(inv.duplicates, 1)
        with self.assertRaises(ValueError):
            inv.verify()
        with self.assertRaises(ValueError):
            Inventory("12-1", "c").verify()

    def test_control(self):
        c = Control("12-1", "a")
        self.assertIsNone(c.feed(b"LLUDP1 12-1"))
        self.assertEqual(c.feed(b" a GO\n"), "sending")
        c.sent()
        self.assertEqual(c.feed(b"LLUDP1 12-1 a STOP\n"), "done")
        for data in (b"", b"LLUDP1 12-1 a STOP\n", b"LLUDP1 12-2 a GO\n", b"LLUDP1 12-1 b GO\n"):
            with self.assertRaises(ValueError):
                Control("12-1", "a").feed(data)
        c = Control("12-1", "a")
        c.feed(b"LLUDP1 12-1 a GO\n")
        with self.assertRaises(ValueError):
            c.feed(b"LLUDP1 12-1 a STOP\n")
