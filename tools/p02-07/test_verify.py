"""Pure tests; never start a LAN role."""
import argparse
import importlib.util
import ipaddress
from pathlib import Path
import unittest
from unittest.mock import Mock, patch
from contextlib import nullcontext
import struct
import socket
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import verify_isolation as iso
import verify_recovery as recovery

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


class RecoveryTests(unittest.TestCase):
    @staticmethod
    def row(state, observed):
        return dict(state=state, observed_secs=observed, observed_nanos=0)

    def test_two_losses_and_recovery(self):
        trace = recovery.RecoveryTrace()
        points = {
            1: self.row("online", 1),
            3: self.row("online", 2),  # refresh resets silence origin
            63: self.row("stale", 2),
            81: self.row("online", 3),
            141: self.row("stale", 3),
            381: None,
            401: self.row("online", 4),
            405: self.row("offline", 5),
        }
        row = None
        outcomes = []
        for now in range(406):
            if now in points:
                row = points[now]
            change = trace.observe(row, now)
            if change is not None:
                outcomes.append(change)
        self.assertTrue(trace.complete)
        self.assertEqual([result[1] for result in outcomes], list(recovery.STATES))
        self.assertEqual([result[2] for result in outcomes if result[2] is not None], [60, 60, 300])

    def test_rejects_offline_on_silence_and_early_stale(self):
        for invalid in (self.row("offline", 2), self.row("stale", 1), None):
            trace = recovery.RecoveryTrace()
            trace.observe(self.row("online", 1), 0)
            with self.assertRaises(recovery.p01.Failure):
                trace.observe(invalid, 1)

    def test_rejects_poll_gap_and_regressing_refresh(self):
        trace = recovery.RecoveryTrace()
        trace.observe(self.row("online", 2), 0)
        with self.assertRaises(recovery.p01.Failure):
            trace.observe(self.row("online", 2), 4)
        trace = recovery.RecoveryTrace()
        trace.observe(self.row("online", 2), 0)
        with self.assertRaises(recovery.p01.Failure):
            trace.observe(self.row("online", 1), 1)

    def test_rejects_old_stamp_on_restart_and_stale_mutation(self):
        for invalid in (self.row("online", 1), self.row("stale", 2)):
            trace = recovery.RecoveryTrace()
            for now in range(60):
                trace.observe(self.row("online", 1), now)
            trace.observe(self.row("stale", 1), 60)
            with self.assertRaises(recovery.p01.Failure):
                trace.observe(invalid, 61)

    def test_rejects_early_or_late_forget(self):
        for forget_at in (200, 321):
            trace = recovery.RecoveryTrace()
            # First stale then valid recovery, second stale, wrong forget time.
            row = self.row("online", 1)
            for now in range(81 + forget_at):
                if now == 60:
                    row = self.row("stale", 1)
                elif now == 81:
                    row = self.row("online", 2)
                elif now == 141:
                    row = self.row("stale", 2)
                trace.observe(row, now)
            with self.assertRaises(recovery.p01.Failure):
                trace.observe(None, 81 + forget_at)


    def test_forced_cycle_kills_only_owned_child_and_waits(self):
        child = Mock()
        child.poll.return_value = None
        child.wait.return_value = -9
        args = argparse.Namespace(index=2, address="192.168.10.1/24", name=recovery.SUBJECT,
                                  host=recovery.HOST)
        with patch.object(recovery.p01, "absent") as absent, \
                patch.object(recovery.p01, "owned_child",
                             return_value=nullcontext((child, "out", "err"))) as owned, \
                patch.object(recovery.p01, "ready") as ready, \
                patch.object(recovery.p01, "stop") as stop, \
                patch.object(recovery, "peer_online") as online, \
                patch.object(recovery.time, "monotonic", side_effect=[5, 5, 85]), \
                patch.object(recovery.time, "sleep") as sleep:
            recovery.forced_cycle("cli", "daemon", {}, "scratch", args,
                                  ipaddress.IPv4Address("192.168.10.2"), 1, 80)
        owned.assert_called_once()
        ready.assert_called_once_with(child, "out")
        online.assert_called_once()
        child.kill.assert_called_once_with()
        child.wait.assert_called_once_with(timeout=10)
        stop.assert_not_called()
        self.assertEqual(absent.call_count, 3)
        sleep.assert_called_once_with(80)


if __name__ == "__main__":
    unittest.main()
