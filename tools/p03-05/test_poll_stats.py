import unittest

from poll_comparison import order
from poll_stats import report, revoke_both


class PollComparisonTest(unittest.TestCase):
    def setUp(self):
        self.idle = [dict(wall_ns=s * 10**9, cpu_ns=10**7, voluntary_switches=100)
                     for s in (5, 5, 10)]
        self.revoked = [10**6, 3 * 10**6, 2 * 10**6]
        self.samples = list(range(1, 31))

    def test_weight_by_wall_time(self):
        result = report(self.idle, self.revoked, self.samples, self.samples)
        self.assertEqual(result["cpu_pct"], 0.15)
        self.assertEqual(result["voluntary_per_second"], 15)
        self.assertEqual(result["disconnect"]["p50_ms"], 2)
        self.assertEqual(result["disconnect_ns"], self.revoked)

    def test_reject_bad_counters_or_short_window(self):
        for field, value in (("cpu_ns", -1), ("cpu_ns", True), ("wall_ns", 4_999_999_999),
                             ("voluntary_switches", 0)):
            bad = [*self.idle[:2], {**self.idle[2], field: value}]
            with self.assertRaises(ValueError):
                report(bad, self.revoked, self.samples, self.samples)

    def test_missing_or_extra_samples(self):
        values = [self.idle, self.revoked, self.samples, self.samples]
        for index, original in enumerate(values):
            for changed in (original[:-1], original + original[:1]):
                with self.assertRaises(ValueError):
                    report(*values[:index], changed, *values[index + 1:])
        with self.assertRaises(ValueError):
            report(self.idle, [0, 1, 2], self.samples, self.samples)

    def test_require_live_pair_before_revoking(self):
        with self.assertRaises(RuntimeError):
            revoke_both([], lambda: self.fail("unexpected revoke"))

    def test_reverse_on_main(self):
        self.assertEqual(order("pull_request"), (50, 20, 10))
        self.assertEqual(order("push"), (10, 20, 50))
        self.assertEqual(order("workflow_dispatch"), (50, 20, 10))
