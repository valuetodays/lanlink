#!/usr/bin/env python3
"""Build/verify the one-NIC NoCloud fixture. No host networking changes."""
import argparse
from pathlib import Path
import re
import unittest

import yaml

NETWORK = {"version": 2, "ethernets": {"private": {
    "match": {"macaddress": "02:00:00:00:02:01"}, "set-name": "lanlink0",
    "dhcp4": False, "dhcp6": False, "accept-ra": False, "link-local": [],
    "addresses": ["192.0.2.1/24"]
}}}
# The guest independently checks actual state; no external connectivity probe.
RUNTIME = '''import json
from pathlib import Path
import subprocess
import sys

def check(condition, label):
    if not condition:
        raise ValueError(label)

def validate(interfaces, addresses, routes4, routes6, carrier, mac, service):
    check(set(interfaces) == {"lo", "lanlink0"}, "interfaces")
    check(mac == "02:00:00:00:02:01" and carrier == "1", "link")
    check(len(addresses) == 1 and addresses[0].get("ifname") == "lanlink0", "address_interface")
    actual = {(a["family"], a["local"], a["prefixlen"]) for a in addresses[0]["addr_info"]}
    check(actual == {("inet", "192.0.2.1", 24)}, "addresses")
    forbidden = {"default", "0.0.0.0/0", "::/0"}
    check(not any(route.get("dst") in forbidden for route in routes4 + routes6), "default_route")
    check(any(route.get("dst") == "192.0.2.0/24" and route.get("dev") == "lanlink0" for route in routes4), "connected_route")
    check(service.get("LoadState") == "loaded" and service.get("Result") == "success"
          and service.get("ExecMainStatus") == "0"
          and int(service.get("ExecMainStartTimestampMonotonic", "0")) > 0, "wait_online")

def ip(*args):
    return json.loads(subprocess.check_output(["ip", "-j", *args], timeout=5))

def main():
    try:
        os_release = dict(line.rstrip().split("=", 1) for line in Path("/etc/os-release").read_text().splitlines() if "=" in line)
        check(os_release["ID"].strip('"') == "ubuntu" and os_release["VERSION_ID"].strip('"') == "24.04", "os")
        root = Path("/sys/class/net")
        service = dict(line.split("=", 1) for line in subprocess.check_output(
            ["systemctl", "show", "systemd-networkd-wait-online.service", "-p", "LoadState",
             "-p", "Result", "-p", "ExecMainStatus", "-p", "ExecMainStartTimestampMonotonic"],
            text=True, timeout=5).splitlines() if "=" in line)
        validate([p.name for p in root.iterdir()], ip("addr", "show", "dev", "lanlink0"),
                 ip("-4", "route", "show", "table", "all"), ip("-6", "route", "show", "table", "all"),
                 (root / "lanlink0/carrier").read_text().strip(),
                 (root / "lanlink0/address").read_text().strip(), service)
        message = "LANLINK_PRIVATE_NIC nonce=" + sys.argv[1] + " os=ubuntu-24.04 nic=one-static no-default-route wait-online=success"
        with open("/dev/ttyS0", "w", encoding="ascii") as serial:
            serial.write("\\n" + message + "\\n")
    except (OSError, ValueError, KeyError, subprocess.SubprocessError):
        # Only a fixed failure label on serial, never interfaces or host-specific data.
        with open("/dev/ttyS0", "w", encoding="ascii") as serial:
            serial.write("\\nLANLINK_PRIVATE_NIC_CHECK_FAILED\\n")
        raise SystemExit(1)

if __name__ == "__main__":
    main()
'''


def expected(nonce):
    if not re.fullmatch(r"[0-9]+-[0-9]+", nonce):
        raise ValueError("invalid nonce")
    return {
        "meta-data": {"instance-id": "lanlink-private-" + nonce, "local-hostname": "lanlink-private"},
        "network-config": NETWORK,
        "user-data": {"ssh_pwauth": False, "disable_root": True, "package_update": False,
                      "package_upgrade": False, "runcmd": [["python3", "-I", "-c", RUNTIME, nonce]]},
    }


def build(directory, nonce):
    for name, value in expected(nonce).items():
        prefix = "#cloud-config\n" if name == "user-data" else ""
        (directory / name).write_text(prefix + yaml.safe_dump(value), encoding="utf-8")


def verify(directory, nonce):
    for name, value in expected(nonce).items():
        if yaml.safe_load((directory / (name + ".extracted")).read_text(encoding="utf-8")) != value:
            raise ValueError("seed profile mismatch")
    compile(RUNTIME, "private-nic-guest", "exec")


class Tests(unittest.TestCase):
    def test_actual_state_validation(self):
        scope = {"__name__": "fixture"}
        exec(compile(RUNTIME, "private-nic-fixture", "exec"), scope)
        args = [["lo", "lanlink0"], [{"ifname": "lanlink0", "addr_info": [
            {"family": "inet", "local": "192.0.2.1", "prefixlen": 24}]}],
            [{"dst": "192.0.2.0/24", "dev": "lanlink0"}], [], "1", "02:00:00:00:02:01",
            {"LoadState": "loaded", "Result": "success", "ExecMainStatus": "0",
             "ExecMainStartTimestampMonotonic": "123"}]
        scope["validate"](*args)
        for index, bad in [(0, ["lo", "lanlink0", "eth1"]), (2, [{"dst": "default"}]),
                           (3, [{"dst": "::/0"}]), (4, "0"), (5, "00:00:00:00:00:00"),
                           (6, {"LoadState": "masked", "Result": "success"})]:
            with self.subTest(index=index), self.assertRaises(ValueError):
                scope["validate"](*(args[:index] + [bad] + args[index + 1:]))
        bad = [{"ifname": "lanlink0", "addr_info": [
            {"family": "inet", "local": "192.0.2.2", "prefixlen": 24}]}]
        with self.assertRaises(ValueError):
            scope["validate"](*(args[:1] + [bad] + args[2:]))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["build", "verify", "self-test"])
    parser.add_argument("nonce", nargs="?")
    parser.add_argument("directory", nargs="?", type=Path)
    args = parser.parse_args()
    if args.mode == "self-test":
        return 0 if unittest.TextTestRunner(verbosity=2).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(Tests)).wasSuccessful() else 1
    if args.nonce is None or args.directory is None:
        parser.error("nonce and directory required")
    if args.mode == "build":
        build(args.directory, args.nonce)
    else:
        verify(args.directory, args.nonce)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
