import unittest

from resource_review import delta, trend


class ResourceTests(unittest.TestCase):
    def test_chronological_windows(self):
        rows = [(5, value, 0) for value in (200, 100, 600, 500, 300, 400)]
        result = trend(rows)
        self.assertEqual(result["early_late_kib"], [150, 350])
        self.assertEqual(result["resource_samples"], [5] * 6)
        self.assertEqual(result["resident_samples_kib"], [row[1] for row in rows])

    def test_invalid_windows(self):
        for rows in ([], [(1, 10)] * 2, [(0, 1)] * 3, [(1, 0)] * 3):
            with self.assertRaises(ValueError):
                trend(rows)

    def test_counters(self):
        self.assertIsNone(delta(None, None))
        self.assertEqual(delta([12, 3], [19, 5]), [7, 2])
        for end in ([11, 4], [13, 2]):
            with self.assertRaises(ValueError):
                delta([12, 3], end)
