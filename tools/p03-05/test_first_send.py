import unittest

from directional import limits, matrix, packet, report, stream


class FirstSendTests(unittest.TestCase):
    def test_snapshot_product_mapping(self):
        from first_send import snapshot_matrix

        cases = snapshot_matrix("pull_request", 1, 3, 4, 2)
        self.assertEqual(cases, [("stock50", 1), ("queue50", 3), ("short50", 4),
                                 ("pages50", 2), ("multi1", 1), ("multi2", 2)])
        self.assertEqual(snapshot_matrix("push", 1, 3, 4, 2), cases[::-1])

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


class TimelineTests(unittest.TestCase):
    def test_decision_boundary(self):
        from timeline import check

        line = (
            "E3c7 rows=672 lag=250 sent=250000001 recv=1050000050 lead=1050000030 "
            "done=0 status=50000000 TIMING tick=1 open=2 hard=5000000002 decode=3 "
            "capture=4 built=5 write=6 tick=250000008 open=250000010 hard=5250000010 "
            "decode=250000012 base=250000020 queued=250000021 soft=1050000020 "
            "held=250000022 tick=1050000010 drop=1050000012 free=1050000015 "
            "idle=1050000020 busy=1050000021 write=1050000022"
        )
        check(line, 672, 250)
        for old, new in (("done=0", "done=2000000000"),
                         ("idle=1050000020", "idle=1050000019"),
                         ("soft=1050000020", "soft=1050000021"),
                         ("idle=", "held="),
                         ("busy=1050000021", "busy=1050000021 busy=1050000021")):
            with self.subTest(old=old), self.assertRaises(ValueError):
                check(line.replace(old, new), 672, 250)
