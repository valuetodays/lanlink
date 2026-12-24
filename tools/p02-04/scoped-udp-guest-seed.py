#!/usr/bin/env python3
"""Create and verify role-specific UDP experiment media; no host networking changes."""
import argparse
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

SPEC = importlib.util.spec_from_file_location("dual_nic_guest_seed", Path(__file__).with_name("dual-nic-guest-seed.py"))
BASE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BASE)
ROLES = BASE.ROLES
RUNTIME = Path(__file__).with_name("scoped-udp-guest-runtime.py").read_text(encoding="utf-8")


def expected(nonce, role):
    profile = BASE.expected(nonce, role)
    profile["meta-data"]["instance-id"] = "lanlink-scope-" + nonce + "-" + role
    command = profile["user-data"]["runcmd"][0]
    runtime = command[3] + "\n" + RUNTIME + "\nif __name__ == '__main__':\n    run_scope_fixture(sys.argv[1], sys.argv[2])\n"
    compile(runtime, "scope-guest-" + role, "exec")
    profile["user-data"]["runcmd"] = [["python3", "-I", "-c", runtime, nonce, role]]
    return profile


def build(nonce, output):
    for role in ROLES:
        profile = expected(nonce, role)
        with tempfile.TemporaryDirectory() as work:
            directory = Path(work)
            for name, value in profile.items():
                prefix = "#cloud-config\n" if name == "user-data" else ""
                (directory / name).write_text(prefix + yaml.safe_dump(value), encoding="utf-8")
            iso = output / ("scope-" + role + ".iso")
            subprocess.run(["genisoimage", "-quiet", "-output", str(iso), "-volid", "cidata",
                            "-joliet", "-rock", *profile], cwd=directory, check=True, timeout=30)
            info = subprocess.check_output(["isoinfo", "-d", "-i", str(iso)], text=True, timeout=10)
            if not any(line.strip().lower() == "volume id: cidata" for line in info.splitlines()):
                raise ValueError("seed volume label")
            files = subprocess.check_output(["isoinfo", "-R", "-i", str(iso), "-f"], text=True, timeout=10)
            if sorted(files.splitlines()) != sorted("/" + name for name in profile):
                raise ValueError("seed entries")
            for name, value in profile.items():
                data = subprocess.check_output(["isoinfo", "-R", "-i", str(iso), "-x", "/" + name], timeout=10)
                if data != (directory / name).read_bytes() or yaml.safe_load(data) != value:
                    raise ValueError("seed content")
            print("[PASS] role=" + role + " exact CIDATA entries and configuration")


class SeedTests(unittest.TestCase):
    def test_profile(self):
        for role in ROLES:
            profile = expected("123-1", role)
            command = profile["user-data"]["runcmd"][0]
            self.assertEqual(command[-2:], ["123-1", role])
            self.assertIn("LANLINK_DUAL_TOPOLOGY role=", command[3])
            self.assertIn("run_scope_fixture(sys.argv[1], sys.argv[2])", command[3])
            self.assertEqual(profile["network-config"], BASE.expected("123-1", role)["network-config"])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["build", "self-test"])
    parser.add_argument("nonce", nargs="?")
    parser.add_argument("output", nargs="?", type=Path)
    args = parser.parse_args()
    if args.mode == "self-test":
        spec = importlib.util.spec_from_file_location("scope_runtime", Path(__file__).with_name("scoped-udp-guest-runtime.py"))
        runtime = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(runtime)
        suite = unittest.TestSuite([
            unittest.defaultTestLoader.loadTestsFromTestCase(runtime.Tests),
            unittest.defaultTestLoader.loadTestsFromTestCase(SeedTests)])
        return 0 if unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful() else 1
    if args.nonce is None or args.output is None:
        parser.error("nonce and output required")
    build(args.nonce, args.output.resolve())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
