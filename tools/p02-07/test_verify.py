"""Pure tests; never start a LAN role."""
import argparse
import importlib.util
import ipaddress
from pathlib import Path
import unittest
from unittest.mock import Mock
import struct
import socket
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import verify_isolation as iso

spec = importlib.util.spec_from_file_location("p02_verify", Path(__file__).with_name("verify.py"))
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


class VerifyTests(unittest.TestCase):
    def args(self, **overrides):
        values = dict(authorized_lab=True, ack_plaintext=True, index=2,
                      address="192.0.2.1/24", peer_ip="192.0.2.2",
                      name="p02-a", host="p02-lab", peer_name="p02-b",
                      peer_host="p02-lab", samples=30, hold_seconds=900)
        values.update(overrides)
        return argparse.Namespace(**values)

    def test_scope_and_confirmation(self):
        self.assertEqual(v.validate_network(self.args())[1], ipaddress.IPv4Address("192.0.2.2"))
        for update in (dict(authorized_lab=False), dict(ack_plaintext=False),
                       dict(index=0), dict(peer_ip="198.51.100.2"),
                       dict(peer_ip="192.0.2.255"), dict(peer_ip="192.0.2.1"),
                       dict(address="127.0.0.1/24", peer_ip="127.0.0.2"),
                       dict(name="real-name"), dict(samples=0)):
            with self.subTest(update=update), self.assertRaises(v.p01.Failure):
                v.validate_network(self.args(**update))

    def test_exact_observation(self):
        peer = ipaddress.IPv4Address("192.0.2.2")
        row = dict(interface_scope=2, ipv4=str(peer), port=2425,
                   name_hex=b"p02-b".hex(), host_hex=b"p02-lab".hex())
        self.assertTrue(v.matches(row, 2, peer, "p02-b", "p02-lab"))
        for key, value in (("interface_scope", 3), ("ipv4", "192.0.2.3"),
                           ("port", 1234), ("name_hex", "00"), ("host_hex", "00")):
            self.assertFalse(v.matches(dict(row, **{key: value}), 2, peer, "p02-b", "p02-lab"))

    def test_metrics(self):
        self.assertEqual(v.metrics([0.2, 0.1, 0.3], 4),
                         dict(attempts=4, success=3, failed=1, failure_rate=0.25,
                              p50_ms=200.0, p95_ms=300.0))
        self.assertIsNone(v.metrics([], 30)["p95_ms"])
        self.assertEqual(v.metrics([], 30)["failure_rate"], 1.0)


class IsolationTests(unittest.TestCase):
    def test_scope_and_distinct(self):
        a, _ = iso.scope(3, "192.168.10.1/24", "192.168.10.2")
        b, _ = iso.scope(4, "192.168.11.1/24", "192.168.11.2")
        iso.distinct(3, a, 4, b)
        for index, address, peer in ((0, "192.168.10.1/24", "192.168.10.2"),
                                     (3, "192.168.10.1/24", "192.168.11.2"),
                                     (3, "192.168.10.1/24", "192.168.10.255"),
                                     (3, "8.8.8.1/24", "8.8.8.2")):
            with self.assertRaises(iso.p01.Failure):
                iso.scope(index, address, peer)
        with self.assertRaises(iso.p01.Failure):
            iso.distinct(3, a, 3, b)
        with self.assertRaises(iso.p01.Failure):
            iso.distinct(3, a, 4, a)

    @staticmethod
    def packet(src, dst, body, sport=2425, dport=2425):
        udp = struct.pack("!HHHH", sport, dport, len(body) + 8, 0) + body
        ip = struct.pack("!BBHHHBBH4s4s", 0x45, 0, 20 + len(udp), 0, 0, 1, 17, 0,
                         ipaddress.IPv4Address(src).packed, ipaddress.IPv4Address(dst).packed)
        return ip + udp

    def test_witness_requires_real_stimuli(self):
        iface, peer = iso.scope(3, "192.168.10.1/24", "192.168.10.2")
        witness = iso.Witness(iface, peer, False)
        for dst in ("192.168.10.1", "192.168.10.255"):
            packet = self.packet(str(peer), dst, iso.entry(1, False))
            self.assertIsNotNone(iso.udp_ipv4(packet))
            self.assertIsNone(iso.udp_ipv4(packet[:-1]))
            witness.observe(packet)
        witness.verify()
        witness.observe(self.packet(str(iface.ip), str(peer), b"1:1:p02-iso-host-01:p02-lab:3:"))
        with self.assertRaises(iso.p01.Failure):
            witness.verify()

    def test_control_requires_answer_and_correct_port(self):
        iface, peer = iso.scope(3, "192.168.10.1/24", "192.168.10.2")
        witness = iso.Witness(iface, peer, True)
        for dst in ("192.168.10.1", "192.168.10.255"):
            witness.observe(self.packet(str(peer), dst, iso.entry(1, True), sport=9999))
        with self.assertRaises(iso.p01.Failure):
            witness.verify()
        for dst in ("192.168.10.1", "192.168.10.255"):
            witness.observe(self.packet(str(peer), dst, iso.entry(1, True)))
        with self.assertRaises(iso.p01.Failure):
            witness.verify()
        witness.observe(self.packet(str(iface.ip), str(peer), b"1:1:p02-iso-host-01:p02-lab:3:"))
        witness.verify()


    def test_negative_probe_only_tolerates_winsock_port_unreachable(self):
        reset = ConnectionResetError("synthetic")
        reset.winerror = 10054
        other = ConnectionResetError("synthetic other")
        other.winerror = 10052
        datagram = (b"synthetic", ("192.168.10.1", 2425))
        sock = Mock()
        sock.recvfrom.side_effect = [socket.timeout(), reset, datagram]
        self.assertEqual(iso.probe_receive(sock, False), (None, False))
        self.assertEqual(iso.probe_receive(sock, False), (None, True))
        self.assertEqual(iso.probe_receive(sock, False), (datagram, False))
        sock.recvfrom.side_effect = reset
        with self.assertRaises(ConnectionResetError):
            iso.probe_receive(sock, True)
        sock.recvfrom.side_effect = other
        with self.assertRaises(ConnectionResetError):
            iso.probe_receive(sock, False)
        sock.recvfrom.side_effect = ConnectionResetError("no winerror")
        with self.assertRaises(ConnectionResetError):
            iso.probe_receive(sock, False)
        sock.recvfrom.side_effect = OSError("unrelated")
        with self.assertRaises(OSError):
            iso.probe_receive(sock, False)


if __name__ == "__main__":
    unittest.main()
