"""Offline negative tests for the P03 acceptance tool."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import verify as v


class Acceptance(unittest.TestCase):
    def setUp(self):
        self.pin = {"commit": "a" * 40, "version": "0.1.0-dev",
                    "product": {"run": "12", "attempt": "1", "artifact": "101", "sha256": "b" * 64},
                    "desktop": {"run": "13", "attempt": "1", "artifact": "102", "sha256": "c" * 64}}

    def test_reject_untrusted_pin(self):
        v.validate(self.pin)
        for key, value in [("artifact", "101"), ("run", "12"), ("attempt", "0"), ("sha256", "X")]:
            with self.subTest(key=key), patch.dict(self.pin["desktop"], {key: value}):
                with self.assertRaises(v.p01.Failure):
                    v.validate(self.pin)

    def test_incorrect_product_archive_never_runs(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(v.p01, "provenance") as run:
            root = Path(tmp)
            archive = root / "wrong.zip"
            archive.write_bytes(b"synthetic")
            with self.assertRaises(v.p01.Failure):
                v.paired(archive, archive, self.pin, root, {})
            run.assert_not_called()

    def test_pr_or_mismatched_manifest_never_runs(self):
        fields = dict(artifact_schema="2", event="push", git_commit=self.pin["commit"],
                      git_tag="none", pr_head_sha="none", target=v.p01.TARGET,
                      version=self.pin["version"], run_id="12", run_attempt="1")
        with tempfile.TemporaryDirectory() as tmp, patch.object(v.p01, "provenance") as run, \
                patch.object(v.p01, "extract"), patch.object(v.p01, "checksums"):
            root = Path(tmp)
            (root / "product").mkdir()
            for key, value in [("event", "pull_request"), ("target", "other"), ("version", "0.2"),
                               ("git_commit", "b" * 40), ("run_id", "1"), ("run_attempt", "2")]:
                modified = {**fields, key: value}
                (root / "product/BUILD-MANIFEST.txt").write_text(
                    "".join(f"{k}={val}\n" for k, val in modified.items()), encoding="utf-8")
                with self.subTest(key=key), self.assertRaises(v.p01.Failure):
                    v.paired(root, root, self.pin, root, {})
            run.assert_not_called()

    def report(self, *args):
        output = io.StringIO()
        with patch.object(sys, "argv", ["verify.py", "SENSITIVE", "SENSITIVE", *args]), \
                contextlib.redirect_stdout(output):
            code = v.main()
        self.assertEqual(code, 1)
        self.assertNotIn("SENSITIVE", output.getvalue())
        result = json.loads(output.getvalue().split("[END] ")[1])
        self.assertGreaterEqual(result["elapsed_seconds"], 0)
        self.assertTrue(result["start_utc"] and result["end_utc"])
        self.assertEqual(result["network"], "not_run")
        return result

    def test_explicit_local_account_and_bounded_rounds(self):
        with patch.object(v, "paired") as pair:
            for args in [("--preflight",), ("--rounds", "2"), ("--preflight", "--rounds", "11"),
                         ("--preflight", "--isolated-account", "--rounds", "0")]:
                self.assertEqual(self.report(*args)["step"], "blocked")
            pair.assert_not_called()

    def test_failure_omits_input_path_and_exception_text(self):
        with patch.object(v, "paired", side_effect=OSError("SENSITIVE /home/SENSITIVE")):
            result = self.report()
        self.assertEqual(result["pair"], "fail")
        self.assertEqual(result["disabled_ipc"], "not_run")

    def test_new_report_only_and_no_failure_details(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(v, "paired", side_effect=OSError("SENSITIVE")):
            path = Path(tmp) / "SENSITIVE.json"
            first = self.report("--report", str(path))
            self.assertEqual(json.loads(path.read_text(encoding="utf-8")), first)
            self.assertEqual(self.report("--report", str(path))["step"], "report_failed")
            self.assertEqual(json.loads(path.read_text(encoding="utf-8")), first)
