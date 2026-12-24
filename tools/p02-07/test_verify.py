"""Pure tests; never start a LAN role."""
import argparse
import importlib.util
import ipaddress
from pathlib import Path
import unittest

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


if __name__ == "__main__":
    unittest.main()
