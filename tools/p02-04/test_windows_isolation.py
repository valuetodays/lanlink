import importlib.util
from pathlib import Path
import socket
import unittest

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


if __name__ == "__main__":
    unittest.main()
