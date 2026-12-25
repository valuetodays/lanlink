import importlib.util
from pathlib import Path
import socket
import unittest
from unittest.mock import Mock, patch

SPEC = importlib.util.spec_from_file_location(
    "fixture", Path(__file__).with_name("verify-windows-isolation.py")
)
fixture = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(fixture)


class IsolationFixtureTests(unittest.TestCase):
    def test_inventory_exact_and_order_independent(self):
        expected = [fixture.LOOPBACK, ("192.0.2.1", 24), ("198.51.100.1", 24)]
        fixture.validate_inventory(list(reversed(expected)), expected, False, False)
        for rows in (expected[:-1], expected + [expected[-1]],
                     expected + [("10.0.0.1", 24)], [expected[0], ("192.0.2.1", 16), expected[2]]):
            with self.assertRaises(RuntimeError):
                fixture.validate_inventory(rows, expected, False, False)
        for default, forwarding in ((True, False), (False, True)):
            with self.assertRaises(RuntimeError):
                fixture.validate_inventory(expected, expected, default, forwarding)

    def test_envelope_validates_source_mode_and_identity(self):
        data = b"1:100:fixture:host:1:"
        fixture.check_envelope(data, ("192.0.2.1", 2425), "192.0.2", b"1")
        for body, source, mode in (
            (data, ("198.51.100.1", 2425), b"1"),
            (data, ("192.0.2.1", 2426), b"1"),
            (data, ("192.0.2.1", 2425), b"3"),
            (b"1:1:other:host:1:", ("192.0.2.1", 2425), b"1"),
        ):
            with self.assertRaises(RuntimeError):
                fixture.check_envelope(body, source, "192.0.2", mode)

    def test_control_lines_bounded_and_eof(self):
        left, right = socket.socketpair()
        with left, right:
            fixture.write_line(left, "READY")
            self.assertEqual(fixture.read_line(right), "READY")
            left.sendall(b"x" * 128)
            with self.assertRaises(RuntimeError):
                fixture.read_line(right)
            left.shutdown(socket.SHUT_WR)
            with self.assertRaises(RuntimeError):
                fixture.read_line(right)

    def test_text_wire_checks_exact_bytes_and_source(self):
        expected = b"1:102:fixture:host:288:synthetic\0"
        fixture.check_wire(expected, ("192.0.2.1", 2425), "192.0.2", expected)
        for data, source in ((expected[:-1], ("192.0.2.1", 2425)),
                             (expected, ("192.0.2.1", 2426)),
                             (expected, ("198.51.100.1", 2425))):
            with self.assertRaises(RuntimeError):
                fixture.check_wire(data, source, "192.0.2", expected)
        for mode in ("roundtrip", "faults"):
            name, marker = fixture.session_spec(mode)
            self.assertTrue(name.endswith("_in_private_windows_lab"))
            self.assertIn(mode, name)
            self.assertIn("[PASS]", marker)
        with self.assertRaises(RuntimeError):
            fixture.session_spec("unknown")
        self.assertEqual(len(fixture.excluded_text_datagrams()), 3)

    def exercise_text_peer(self, mode, wire):
        udp, conn = Mock(), Mock()
        own = b"1:1:allowed:host:1:"
        incoming = [(data, ("192.0.2.1", 2425)) for data in wire]
        with patch.object(fixture, "receive_peer", side_effect=[*incoming, TimeoutError]), \
                patch.object(fixture, "read_line", return_value="continue"), \
                patch.object(fixture, "write_line") as reply:
            fixture.text_session_peer(udp, conn, "192.0.2", own, mode)
        self.assertEqual([call.args[1] for call in reply.call_args_list],
                         ["ACTIVE", "TEXT-PASS"])
        self.assertEqual(udp.sendto.call_args_list[0].args, (own, ("192.0.2.255", 2425)))
        return [call.args[0] for call in udp.sendto.call_args_list[1:]]

    def test_roundtrip_peer_script(self):
        initial = b"1:102:fixture:host:288:synthetic\0"
        sent = self.exercise_text_peer("roundtrip", [
            b"1:100:fixture:host:1:", b"1:101:fixture:host:3:",
            initial, initial, b"1:103:fixture:host:33:201\0",
        ])
        self.assertEqual(sent, [
            b"1:200:allowed:host:33:999\0", b"1:202:allowed:host:33:102\0",
            b"1:201:allowed:host:288:peer-fixture\0", b"1:201:allowed:host:288:peer-fixture\0",
        ])

    def test_fault_peer_script(self):
        lost = b"1:102:fixture:host:288:timeout\0"
        sent = self.exercise_text_peer("faults", [
            b"1:100:fixture:host:1:", b"1:101:fixture:host:3:", lost,
            b"1:103:fixture:host:288:barrier\0", b"1:104:fixture:host:32:released\0",
            b"1:105:fixture:host:33:364\0", lost, lost,
            b"1:106:fixture:host:32:timed-out\0", b"1:107:fixture:host:288:revoke\0",
            b"1:108:fixture:host:3:",
        ])
        self.assertEqual(sent[:2], [b"1:301:allowed:host:32:batch\0",
                                    b"1:300:allowed:host:32:batch\0"])
        self.assertEqual(len(sent), 73)
        self.assertEqual(sent.count(b"1:364:allowed:host:288:overflow\0"), 2)
        self.assertEqual(sent[-4:], [
            b"1:400:allowed:host:2:", b"1:401:allowed:host:1:",
            b"1:366:allowed:host:288:after-reentry\0", b"1:502:allowed:host:33:107\0",
        ])


if __name__ == "__main__":
    unittest.main()
