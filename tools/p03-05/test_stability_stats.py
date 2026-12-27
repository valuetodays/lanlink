import unittest

from stability_stats import overlap, summary


class StabilityStats(unittest.TestCase):
    def test_nearest_rank_and_milliseconds(self):
        self.assertEqual(summary([i / 1000 for i in range(30, 0, -1)]),
                         dict(count=30, p50_ms=15, p95_ms=29, max_ms=30))
        self.assertEqual(summary([0.00075])["p95_ms"], 0.75)

    def test_invalid_samples(self):
        for values in ([], [-1], [float("nan")], [float("inf")]):
            with self.assertRaises(ValueError):
                summary(values)

    def test_common_events_include_both_bounds(self):
        self.assertEqual(overlap([(2, 40), (1, 55), (5, 39), (3, 80)]), 35)
        self.assertEqual(overlap([(2, 3), (3, 4)]), 1)
        self.assertEqual(overlap([(2, 3), (4, 5)]), 0)

    def test_invalid_streams(self):
        for spans in ([], [(1, 0)], [(0, 9)]):
            with self.assertRaises(ValueError):
                overlap(spans)
