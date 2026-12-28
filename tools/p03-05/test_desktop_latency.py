import unittest

from desktop_latency import report, sample


class DesktopLatencyTests(unittest.TestCase):
    def test_marker_and_distinct_clock_origins(self):
        self.assertEqual(sample("E1_IN 1 400 100", "IN", 0, 1, 300),
                         [0, 1, 300, 400, 100])
        self.assertEqual(sample("E1_OUT 0 1 2", "OUT", 2, 0, 3), [2, 0, 3, 1, 2])

    def test_reject_malformed_and_mismatched_markers(self):
        for line in ("E1_OUT 1 2 3", "E1_IN 2 2 3", "E1_IN 1 0 3",
                     "E1_IN 1 -2 3", "E1_IN 1 2 3 extra", "E1_IN 1 2  3"):
            with self.subTest(line=line), self.assertRaises(ValueError):
                sample(line, "IN", 0, 1, 5)
        for outer in (0, -1, True, 1.5):
            with self.subTest(outer=outer), self.assertRaises(ValueError):
                sample("E1_IN 1 2 3", "IN", 0, 1, outer)

    def test_coverage_and_nearest_rank(self):
        rows = [[b, i, (b * 10 + i) * 1_000_000, 500_000, 100_000_000]
                for b in range(3) for i in range(1, 11)]
        result = report(rows, rows)
        self.assertEqual(result["inbound_outer"],
                         dict(count=30, p50_ms=15.0, p95_ms=29.0, max_ms=30.0))
        self.assertEqual(result["outbound_final_frame_gap"]["p50_ms"], 100.0)
        for bad in (rows[:-1], rows + rows[:1], rows[::-1], rows[:1] + rows[:-1],
                    [[0, 1, -1, 2, 3]] + rows[1:]):
            with self.assertRaises(ValueError):
                report(bad, rows)


if __name__ == "__main__":
    unittest.main()
