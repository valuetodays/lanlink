import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest

import verify_prototype as v


def report():
    fixture = v.expected_steps()
    return dict(schema=1, candidate="egui", mode="headless",
                scenario=fixture["scenario"],
                steps=[dict(action=x["action"], observed=x["expected"])
                       for x in fixture["steps"]])


def encode(value):
    return json.dumps(value, ensure_ascii=False).encode("utf-8")


class ContractTests(unittest.TestCase):
    def test_expected_trace(self):
        self.assertEqual(v.verify_report(encode(report()), "egui", "headless"), 10)

    def test_missing_duplicate_reordered_or_wrong_observation(self):
        base = report()
        for steps in (base["steps"][:-1], base["steps"] + base["steps"][:1],
                      list(reversed(base["steps"]))):
            with self.subTest(steps=steps), self.assertRaises(v.Failure):
                v.verify_report(encode(dict(base, steps=steps)), "egui", "headless")
        changed = copy.deepcopy(base)
        changed["steps"][3]["observed"] = "garbled"
        with self.assertRaises(v.Failure):
            v.verify_report(encode(changed), "egui", "headless")

    def test_identity_and_schema(self):
        for change in (dict(candidate="qt"), dict(mode="windowed"),
                       dict(schema=True), dict(schema=2), dict(scenario="other"),
                       dict(extra="unexpected")):
            with self.subTest(change=change), self.assertRaises(v.Failure):
                v.verify_report(encode(dict(report(), **change)), "egui", "headless")

    def test_reject_invalid_or_oversize_json(self):
        for raw in (b"not json", b"\xff", b" " * 65537, b"[]",
                    b'{"schema":1,"schema":1}'):
            with self.subTest(size=len(raw)), self.assertRaises(v.Failure):
                v.verify_report(raw, "egui", "headless")

    def test_owned_process_success(self):
        # This fixture proves the harness, not a GUI or candidate.
        with tempfile.TemporaryDirectory() as directory:
            script = Path(directory) / "fixture.py"
            script.write_text("import sys\n"
                              "assert sys.argv[1:] == ['--prototype-self-test', '--mode', 'headless']\n"
                              "sys.stdout.buffer.write(" + repr(encode(report())) + ")\n",
                              encoding="utf-8")
            count, elapsed, stderr_bytes = v.run_candidate(
                [sys.executable, str(script)], "egui", "headless", 10)
            self.assertEqual(count, 10)
            self.assertGreaterEqual(elapsed, 0)
            self.assertEqual(stderr_bytes, 0)

    def test_nonzero_exit_even_with_valid_report(self):
        program = "import sys; sys.stdout.buffer.write(" + repr(encode(report())) + "); sys.exit(3)"
        with self.assertRaisesRegex(v.Failure, "nonzero"):
            v.run_candidate([sys.executable, "-c", program], "egui", "headless", 10)

    def test_timeout(self):
        with self.assertRaisesRegex(v.Failure, "timed out"):
            v.run_candidate([sys.executable, "-c", "import time; time.sleep(10)"],
                            "egui", "headless", 1)

    def test_invalid_mode_and_budget(self):
        for mode, timeout in (("other", 10), ("headless", 0), ("headless", 61)):
            with self.assertRaises(v.Failure):
                v.run_candidate([sys.executable], "egui", mode, timeout)


if __name__ == "__main__":
    unittest.main()
