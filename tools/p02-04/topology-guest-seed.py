#!/usr/bin/env python3
"""Role-specific, isolated topology seeds derived from the verified single-NIC fixture."""
import argparse
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

SPEC = importlib.util.spec_from_file_location("private_guest_seed", Path(__file__).with_name("private-guest-seed.py"))
BASE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BASE)
ROLES = {
    "a": ("02:00:00:00:03:01", "192.0.2.11"),
    "b": ("02:00:00:00:03:02", "192.0.2.12"),
    "c": ("02:00:00:00:03:03", "192.0.2.13"),
}


def expected(nonce, role):
    mac, address = ROLES[role]
    profile = BASE.expected(nonce)
    nic = dict(profile["network-config"]["ethernets"]["private"])
    nic["match"] = {"macaddress": mac}
    nic["addresses"] = [address + "/24"]
    profile["network-config"] = {"version": 2, "ethernets": {"private": nic}}
    profile["meta-data"] = {"instance-id": "lanlink-topology-" + nonce + "-" + role,
                            "local-hostname": "lanlink-" + role}
    runtime = BASE.RUNTIME.replace("02:00:00:00:02:01", mac).replace("192.0.2.1\"", address + '"')
    runtime = runtime.replace("LANLINK_PRIVATE_NIC nonce=", "LANLINK_PRIVATE_TOPOLOGY role=" + role + " nonce=")
    compile(runtime, "topology-guest-" + role, "exec")
    profile["user-data"]["runcmd"] = [["python3", "-I", "-c", runtime, nonce]]
    return profile


def build(nonce, output):
    for role in ROLES:
        profile = expected(nonce, role)
        with tempfile.TemporaryDirectory() as work:
            directory = Path(work)
            for name, value in profile.items():
                prefix = "#cloud-config\n" if name == "user-data" else ""
                (directory / name).write_text(prefix + yaml.safe_dump(value), encoding="utf-8")
            iso = output / ("topology-" + role + ".iso")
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


class Tests(unittest.TestCase):
    def test_role_runtime(self):
        for role, (mac, address) in ROLES.items():
            profile = expected("123-1", role)
            runtime = profile["user-data"]["runcmd"][0][3]
            scope = {"__name__": "fixture"}
            exec(compile(runtime, "fixture", "exec"), scope)
            service = {"LoadState": "loaded", "Result": "success", "ExecMainStatus": "0",
                       "ExecMainStartTimestampMonotonic": "123"}
            def validate(candidate_mac, candidate_ip):
                scope["validate"](["lo", "lanlink0"], [{"ifname": "lanlink0", "addr_info": [
                    {"family": "inet", "local": candidate_ip, "prefixlen": 24}]}],
                    [{"dst": "192.0.2.0/24", "dev": "lanlink0"}], [], "1", candidate_mac, service)
            validate(mac, address)
            self.assertIn("LANLINK_PRIVATE_TOPOLOGY role=" + role + " nonce=", runtime)
            self.assertEqual(profile["network-config"]["ethernets"]["private"]["addresses"], [address + "/24"])
            for other, (other_mac, other_address) in ROLES.items():
                if other != role:
                    with self.subTest(role=role, other=other):
                        with self.assertRaises(ValueError):
                            validate(other_mac, address)
                        with self.assertRaises(ValueError):
                            validate(mac, other_address)
        self.assertEqual(len({expected("123-1", role)["meta-data"]["instance-id"] for role in ROLES}), 3)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["build", "self-test"])
    parser.add_argument("nonce", nargs="?")
    parser.add_argument("output", nargs="?", type=Path)
    args = parser.parse_args()
    if args.mode == "self-test":
        return 0 if unittest.TextTestRunner(verbosity=2).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(Tests)).wasSuccessful() else 1
    if args.nonce is None or args.output is None:
        parser.error("nonce and output required")
    build(args.nonce, args.output.resolve())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
