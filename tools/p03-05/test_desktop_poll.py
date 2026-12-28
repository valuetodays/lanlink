import unittest

from desktop_poll import evidence, matrix, offset_ms, resources


class DesktopPollTests(unittest.TestCase):
    def test_matrix_and_rotation(self):
        cells = matrix("pull_request")
        self.assertEqual(len(set(cells)), 6)
        self.assertEqual(matrix("push"), cells[::-1])
        self.assertEqual(cells[0], (50, "native"))
        self.assertEqual(cells[-1], (10, "receive-ack"))
        for b in range(3):
            self.assertEqual(sorted(offset_ms(b, i) for i in range(1, 11)), list(range(0, 50, 5)))
        for args in ((-1, 1), (3, 1), (0, 0), (0, 11)):
            with self.assertRaises(ValueError):
                offset_ms(*args)

    def test_cpu_is_weighted_by_actual_elapsed_time(self):
        windows = [[s * 10**9, 10**7, 100] for s in (5, 5, 10)]
        self.assertEqual(resources(windows)["cpu_pct"], 0.15)
        self.assertEqual(resources(windows)["voluntary_per_second"], 15)
        for bad in (windows[:2], [[1, 2, 3]] * 3, [[10**10, -1, 1]] * 3,
                    [[10**10, True, 4]] * 3, [[10**10, 1, 0]] * 3):
            with self.assertRaises(ValueError):
                resources(bad)

    def test_subtract_actual_hold_before_quantiles(self):
        idle = [dict(daemon=[5 * 10**9, 100, 90], desktop=[5 * 10**9, 300, 50])] * 3
        first = [[b, 0] for b in range(3)]
        rows, waits = [], []
        for b in range(3):
            for i in range(1, 11):
                wait = (offset_ms(b, i) + 1) * 10**6
                waits.append(wait)
                rows.append([b, i, 1, wait + 3_000_000, 1, 0, 0, 0, wait + 2_000_000, 1, 0])
        data = evidence(idle, waits, first, rows)
        self.assertEqual(data["adjusted_post"]["p50_ms"], 2)
        self.assertEqual(data["adjusted_inner"]["p95_ms"], 3)
        for bad in (waits[:-1], waits + [0], [-1] + waits[1:], [10**9] * 30, [0] * 30):
            with self.assertRaises(ValueError):
                evidence(idle, bad, first, rows)
        with self.assertRaises(ValueError):
            evidence(idle, waits, first[:2], rows)
        with self.assertRaises(ValueError):
            evidence(idle, waits, first, rows[::-1])
