import unittest

from directional import limits, matrix, packet, report, stream


class FirstSendTests(unittest.TestCase):
    def test_reverse_and_coverage(self):
        cases = matrix("pull_request")
        self.assertEqual(matrix("push"), cases[::-1])
        self.assertEqual(len(cases), 18)
        self.assertEqual(len(set(cases)), 18)
        self.assertEqual(len({limits(r, b)[0] for r in range(3) for b in range(3)}), 9)

    def test_journal_sequence(self):
        for b in range(3):
            numbers = [packet(d, b, i) for d in ("out", "in") for i in range(11)]
            self.assertEqual(numbers, list(range(3 + 4096 * b, 25 + 4096 * b)))
        for args in (("in", -1, 0), ("out", 3, 0), ("in", 0, 11), ("bad", 0, 0)):
            with self.assertRaises(ValueError):
                packet(*args)

    def test_delayed_send_does_not_shorten_next_spacing(self):
        now = 0
        seen = []

        def sleep(seconds):
            nonlocal now
            now += round(seconds * 1e9)

        def record(direction, index):
            seen.append((direction, index))
            if index == 1:
                sleep(0.45)

        periods = [stream(1, b, record, lambda: now, sleep) for b in range(3)]
        self.assertEqual(seen, [(d, i) for d in ("out", "in") for i in range(11)] * 3)
        self.assertEqual(periods[0]["out"][1:4], [300000000, 450000000, 300000000])
        first = {"in": [1, 2, 3], "out": [4, 5, 6]}
        self.assertEqual(report(1, periods, first)["repeat"], 1)
        for bad in (periods[:2], periods * 2, periods[::-1]):
            with self.assertRaises(ValueError):
                report(1, bad, first)
        with self.assertRaises(ValueError):
            report(1, periods, dict(first, out=[1, 2, 0]))
        periods[2]["in"][4] -= 1
        with self.assertRaises(ValueError):
            report(1, periods, first)
