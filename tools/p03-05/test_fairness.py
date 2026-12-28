import unittest

from fairness import ROUNDS, accepted, body, identify, order, report


class FairnessTests(unittest.TestCase):
    def test_balanced_and_complete(self):
        cases = [order(i) for i in range(ROUNDS)]
        self.assertEqual([cases.count((a, b)) for a in range(2) for b in range(2)], [5] * 4)
        rows = [[i, *cases[i], 0, 1, 0, 1000000, 2000000] for i in range(ROUNDS)]
        self.assertEqual(report(rows)["reverse_acks"], 10)
        self.assertEqual(report(rows)["b"]["p95_ms"], 2)
        for bad in (rows[:-1], rows[::-1], [rows[0]] * ROUNDS,
                    [[0, 0, 0, 1, 1, 0, 4, 3]] + rows[1:]):
            with self.assertRaises(RuntimeError):
                report(bad)

    def test_number_body_and_uniqueness(self):
        self.assertEqual(len(body(20, 5)), 16)
        data = b"1:4:fixture:host:8388896:" + body(0, 1) + b"\0"
        self.assertEqual(identify(data, 4, 0, {0, 1}), 1)
        for args in ((4, 0, {0}), (5, 0, {1}), (4, 1, {1})):
            with self.assertRaises(RuntimeError):
                identify(data, *args)

    def test_terminal_must_match_session_and_range(self):
        good = dict(accepted=True, session="1", sequence="2", status="ack_matched")
        self.assertEqual(accepted(good, 1, 2), 2)
        for change in (dict(status="outcome_unknown"), dict(session="2"),
                       dict(sequence="3"), dict(accepted=False)):
            with self.assertRaises(RuntimeError):
                accepted(dict(good, **change), 1, 2)
