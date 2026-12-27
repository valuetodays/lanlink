import unittest

from send_timing import COLUMNS, breakdown, decode

LINE = (b"P03.05C setup=0 status=1 snapshot=2 resolve=3 subscribe=4 "
        b"submit=5 terminal=6 finish=7\n")


class SendTimingTest(unittest.TestCase):
    def test_exact_boundary_and_residual(self):
        self.assertEqual(decode(LINE, 28), [*range(8), 0])
        self.assertEqual(decode(LINE, 100), [*range(8), 72])
        for total in (27, 0, -1, 100.0, True):
            with self.assertRaises(ValueError):
                decode(LINE, total)

    def test_no_extra_or_reordered_fields_or_diagnostics(self):
        for bad in (b"", LINE[:-1], LINE + LINE, LINE + b"private", b"private" + LINE,
                    LINE.replace(b" status=1", b""), LINE.replace(b"status", b"setup"),
                    LINE.replace(b"setup=0 status=1", b"status=1 setup=0"),
                    LINE.replace(b"1", b"-1"), LINE.replace(b"1", b"1.0"),
                    LINE.replace(b"1", b"01"), LINE.replace(b"1", b"1" * 20)):
            with self.assertRaises(ValueError) as error:
                decode(bad, 100)
            self.assertEqual(str(error.exception), "invalid send timing")

    def test_weight_by_time_not_by_sample_percentages(self):
        rows = [[0, i * 1_000_000, *([0] * 6), 1_000_000] for i in range(1, 31)]
        result = breakdown(rows, list(map(sum, rows)))
        self.assertEqual(tuple(result["stages"]), COLUMNS)
        self.assertEqual(result["stages"]["status"], dict(
            count=30, p50_ms=15, p95_ms=29, max_ms=30, mean_ms=15.5,
            share_pct=round(100 * 465 / 495, 3),
        ))

    def test_reject_incomplete_or_corrupt_rows(self):
        good = decode(LINE, 100)
        for row in (good[:-1], [1, *good[1:]], [False, *good[1:]], [-1, 2, *good[2:]]):
            with self.assertRaises(ValueError):
                breakdown([good] * 29 + [row], [100] * 30)
        for count in (0, 29, 31):
            with self.assertRaises(ValueError):
                breakdown([good] * count, [100] * count)
        with self.assertRaises(ValueError):
            breakdown([good] * 30, [100] * 29)
