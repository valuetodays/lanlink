import unittest

from desktop_latency import report, sample


class DesktopLatencyTests(unittest.TestCase):
    def test_marker_and_distinct_clock_origins(self):
        self.assertEqual(sample("E1_IN 1 400 100 0 0 0 150 200 1", "IN", 0, 1, 300),
                         [0, 1, 300, 400, 100, 0, 0, 0, 150, 200, 1])
        self.assertEqual(sample("E1_OUT 0 6 2 1 2 4 3 5 0", "OUT", 2, 0, 3), [2, 0, 3, 6, 2, 1, 2, 4, 3, 5, 0])

    def test_reject_malformed_and_mismatched_markers(self):
        for line in ("E1_OUT 1 2 3", "E1_IN 2 2 3", "E1_IN 1 0 3",
                     "E1_IN 1 -2 3", "E1_IN 1 2 3 extra", "E1_IN 1 2  3"):
            with self.subTest(line=line), self.assertRaises(ValueError):
                sample(line, "IN", 0, 1, 5)
        for outer in (0, -1, True, 1.5):
            with self.subTest(outer=outer), self.assertRaises(ValueError):
                sample("E1_IN 1 2 3 0 0 0 1 2 0", "IN", 0, 1, outer)

    def test_stage_order(self):
        for marks in ("1 4 3 5 6 0", "1 2 6 3 5 0", "1 2 3 6 5 0", "1 2 3 4 8 0"):
            with self.assertRaises(ValueError):
                sample("E1_OUT 1 7 2 " + marks, "OUT", 0, 1, 9)
        with self.assertRaises(ValueError):
            sample("E1_IN 1 7 2 1 2 3 4 5 0", "IN", 0, 1, 9)

    def test_coverage_and_nearest_rank(self):
        rows = [[b, i, (b * 10 + i) * 1_000_000, 500_000, 100_000_000]
                for b in range(3) for i in range(1, 11)]
        sent = [row + [1, 2, 200000, 100000, 300000, 0] for row in rows]
        rows = [row + [0, 0, 0, 100000, 300000, 1] for row in rows]
        native = report(rows, sent, None)
        self.assertIsNone(native["cadence_ms"])
        self.assertEqual(native["observation"], "native-xvfb-update-clip")
        self.assertNotIn("outbound_model_to_output", native)
        self.assertEqual(native["outbound_final_update_gap"]["p50_ms"], 100.0)
        self.assertEqual(native["inbound_delayed_rows"], 30)
        result = report(rows, sent, 100)
        self.assertEqual(result["outbound_ready_to_model"]["p50_ms"], 0.1)
        self.assertEqual(result["inbound_delayed_rows"], 30)
        self.assertEqual(report(rows, sent, 10)["cadence_ms"], 10)
        with self.assertRaises(ValueError):
            report(rows, sent, 50)
        self.assertEqual(result["inbound_outer"],
                         dict(count=30, p50_ms=15.0, p95_ms=29.0, max_ms=30.0))
        self.assertEqual(result["outbound_final_frame_gap"]["p50_ms"], 100.0)
        for bad in (rows[:-1], rows + rows[:1], rows[::-1], rows[:1] + rows[:-1],
                    [[0, 1, -1, 2, 3]] + rows[1:]):
            with self.assertRaises(ValueError):
                report(bad, sent, 100)


if __name__ == "__main__":
    unittest.main()
