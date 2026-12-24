#!/usr/bin/env python3
"""Role-specific dual-NIC topology seeds; no UDP traffic."""
import argparse
import copy
import ipaddress
import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import uuid

import yaml

SPEC = importlib.util.spec_from_file_location("private_guest_seed", Path(__file__).with_name("private-guest-seed.py"))
BASE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BASE)
ROLES = {
    "a": {"lanlink0": ("02:00:00:00:04:01", "192.0.2.1"),
          "lanlink1": ("02:00:00:00:04:02", "198.51.100.1")},
    "b": {"lanlink0": ("02:00:00:00:04:03", "192.0.2.2")},
    "c": {"lanlink0": ("02:00:00:00:04:04", "198.51.100.2")},
}
RUNTIME = r'''import ipaddress
import json
from pathlib import Path
import subprocess
import sys

class CheckFailure(ValueError):
    pass

def check(condition, label):
    if not condition:
        raise CheckFailure(label)

def failure_reason(error):
    if isinstance(error, CheckFailure) and str(error) in {
        "interfaces", "links", "address_interfaces", "link", "addresses", "default_route",
        "route_interface", "connected_routes", "forwarding", "wait_online", "os",
    }:
        return str(error)
    return "runtime_error"

def validate(interfaces, addresses, routes4, routes6, links, service, forwarding):
    check(set(interfaces) == {"lo", *LINKS}, "interfaces")
    check(set(links) == set(LINKS), "links")
    check(len(addresses) == len(LINKS) and {a["ifname"] for a in addresses} == set(LINKS), "address_interfaces")
    expected_routes = set()
    for name, (mac, address) in LINKS.items():
        check(links[name] == (mac, "1"), "link")
        info = next(a["addr_info"] for a in addresses if a["ifname"] == name)
        check(len(info) == 1 and {(a["family"], a["local"], a["prefixlen"]) for a in info}
              == {("inet", address, 24)}, "addresses")
        expected_routes.add((str(ipaddress.ip_network(address + "/24", strict=False)), name))
    validate_routes(routes4, routes6, expected_routes)
    check(len(forwarding) == 2 + 2 * len(LINKS) and all(v == "0" for v in forwarding), "forwarding")
    check(service.get("LoadState") == "loaded" and service.get("Result") == "success"
          and service.get("ExecMainStatus") == "0"
          and int(service.get("ExecMainStartTimestampMonotonic", "0")) > 0, "wait_online")

def validate_routes(routes4, routes6, expected_routes):
    forbidden = {"default", "0.0.0.0/0", "::/0"}
    check(not any(route.get("dst") in forbidden for route in routes4 + routes6), "default_route")
    check(all(route.get("dev") in {"lo", *LINKS} for route in routes4 + routes6), "route_interface")
    connected = {(r.get("dst"), r.get("dev")) for r in routes4
                 if r.get("scope") == "link" and r.get("protocol") == "kernel"
                 and r.get("type", "unicast") == "unicast"}
    check(connected == expected_routes, "connected_routes")

def ip(*args):
    return json.loads(subprocess.check_output(["ip", "-j", *args], timeout=5))

def main():
    try:
        os_release = dict(line.split("=", 1) for line in Path("/etc/os-release").read_text().splitlines() if "=" in line)
        check(os_release["ID"].strip('"') == "ubuntu" and os_release["VERSION_ID"].strip('"') == "24.04", "os")
        root = Path("/sys/class/net")
        service = dict(line.split("=", 1) for line in subprocess.check_output(
            ["systemctl", "show", "systemd-networkd-wait-online.service", "-p", "LoadState",
             "-p", "Result", "-p", "ExecMainStatus", "-p", "ExecMainStartTimestampMonotonic"],
            text=True, timeout=5).splitlines() if "=" in line)
        links = {name: ((root / name / "address").read_text().strip(),
                        (root / name / "carrier").read_text().strip()) for name in LINKS}
        forwarding = [Path("/proc/sys/net/" + family + "/conf/" + name + "/forwarding").read_text().strip()
                      for family in ("ipv4", "ipv6") for name in ("all", *LINKS)]
        validate([p.name for p in root.iterdir()], [a for a in ip("addr", "show") if a["ifname"] != "lo"],
                 ip("-4", "route", "show", "table", "all"), ip("-6", "route", "show", "table", "all"),
                 links, service, forwarding)
        count = "two-static" if len(LINKS) == 2 else "one-static"
        message = "LANLINK_DUAL_TOPOLOGY role=" + ROLE + " nonce=" + sys.argv[1] + " os=ubuntu-24.04 nics=" + count + " no-default-route forwarding=off wait-online=success"
        with open("/dev/ttyS0", "w", encoding="ascii") as serial:
            serial.write("\n" + message + "\n")
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        with open("/dev/ttyS0", "w", encoding="ascii") as serial:
            serial.write("\nLANLINK_DUAL_TOPOLOGY_CHECK_FAILED role=" + ROLE + " nonce=" + sys.argv[1]
                         + " reason=" + failure_reason(error) + "\n")
        raise SystemExit(1)

if __name__ == "__main__":
    main()
'''


def expected(nonce, role):
    profile = copy.deepcopy(BASE.expected(nonce))
    ethernets = {}
    for name, (mac, address) in ROLES[role].items():
        nic = copy.deepcopy(BASE.NETWORK["ethernets"]["private"])
        nic.update({"match": {"macaddress": mac}, "set-name": name, "addresses": [address + "/24"]})
        ethernets[name] = nic
    profile["network-config"] = {"version": 2, "ethernets": ethernets}
    profile["meta-data"] = {"instance-id": "lanlink-dual-" + nonce + "-" + role,
                            "local-hostname": "lanlink-" + role}
    runtime = "ROLE = " + repr(role) + "\nLINKS = " + repr(ROLES[role]) + "\n" + RUNTIME
    compile(runtime, "dual-guest-" + role, "exec")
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
            iso = output / ("dual-" + role + ".iso")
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
        for role, links in ROLES.items():
            profile = expected("123-1", role)
            scope = {"__name__": "fixture"}
            exec(compile(profile["user-data"]["runcmd"][0][3], "fixture", "exec"), scope)
            service = {"LoadState": "loaded", "Result": "success", "ExecMainStatus": "0",
                       "ExecMainStartTimestampMonotonic": "123"}
            addresses = [{"ifname": name, "addr_info": [{"family": "inet", "local": addr, "prefixlen": 24}]}
                         for name, (_, addr) in links.items()]
            routes = [{"dst": str(ipaddress.ip_network(addr + "/24", strict=False)), "dev": name,
                       "scope": "link", "protocol": "kernel"} for name, (_, addr) in links.items()]
            actual_links = {name: (mac, "1") for name, (mac, _) in links.items()}
            args = [["lo", *links], addresses, routes, [], actual_links, service, ["0"] * (2 + 2 * len(links))]
            scope["validate"](*args)
            # ip route show table all includes kernel broadcast routes in the local table.
            broadcast = [{"dst": str(ipaddress.ip_network(addr + "/24", strict=False).broadcast_address),
                          "dev": name, "scope": "link", "protocol": "kernel", "type": "broadcast",
                          "table": "local"} for name, (_, addr) in links.items()]
            scope["validate"](*(args[:2] + [routes + broadcast] + args[3:]))
            extra_route = {"dst": "203.0.113.0/24", "dev": "lanlink0", "scope": "link", "protocol": "kernel"}
            with self.assertRaisesRegex(ValueError, "^connected_routes$"):
                scope["validate"](*(args[:2] + [routes + broadcast + [extra_route]] + args[3:]))
            self.assertEqual(scope["failure_reason"](scope["CheckFailure"]("connected_routes")), "connected_routes")
            self.assertEqual(scope["failure_reason"](ValueError("private path")), "runtime_error")
            self.assertEqual(set(profile["network-config"]["ethernets"]), set(links))
            bad_mac = dict(actual_links, lanlink0=("00:00:00:00:00:00", "1"))
            bad_carrier = dict(actual_links, lanlink0=(links["lanlink0"][0], "0"))
            wrong_address = copy.deepcopy(addresses)
            wrong_address[0]["addr_info"][0]["local"] = "203.0.113.1"
            extra_address = copy.deepcopy(addresses)
            extra_address[0]["addr_info"].append({"family": "inet6", "local": "fe80::1", "prefixlen": 64})
            wrong_route = copy.deepcopy(routes)
            wrong_route[0]["dev"] = "lanlink9"
            for index, bad in [(0, ["lo"]), (0, ["lo", *links, "eth9"]), (1, wrong_address),
                               (1, extra_address), (2, routes[1:]), (2, wrong_route),
                               (2, routes + [{"dst": "default", "dev": "lanlink0"}]),
                               (3, [{"dst": "::/0", "dev": "lanlink0"}]),
                               (4, bad_mac), (4, bad_carrier), (5, {"LoadState": "masked"}),
                               (6, ["1"] + args[6][1:])]:
                with self.subTest(role=role, index=index, bad=bad), self.assertRaises(ValueError):
                    scope["validate"](*(args[:index] + [bad] + args[index + 1:]))
        self.assertEqual(len({expected("123-1", role)["meta-data"]["instance-id"] for role in ROLES}), 3)


def route_self_test():
    # Disposable Linux namespace; no host NICs, forwarding changes, or external traffic.
    if (os.environ.get("GITHUB_ACTIONS") != "true" or
            os.environ.get("LANLINK_RUNNER_ENVIRONMENT") != "github-hosted" or
            os.environ.get("RUNNER_OS") != "Linux"):
        raise ValueError("hosted Linux runner required")
    namespace = "lanlink-dual-" + uuid.uuid4().hex
    def run(*args):
        return subprocess.check_output(["ip", *args], timeout=10)
    run("netns", "add", namespace)
    try:
        for name, (_, address) in ROLES["a"].items():
            run("-n", namespace, "link", "add", name, "type", "dummy")
            run("-n", namespace, "addr", "add", address + "/24", "brd", "+", "dev", name)
            run("-n", namespace, "link", "set", name, "up")
        import json
        routes4 = json.loads(run("-n", namespace, "-j", "-4", "route", "show", "table", "all"))
        routes6 = json.loads(run("-n", namespace, "-j", "-6", "route", "show", "table", "all"))
        expected_routes = {(str(ipaddress.ip_network(addr + "/24", strict=False)), name)
                           for name, (_, addr) in ROLES["a"].items()}
        if not any(r.get("type") == "broadcast" and r.get("scope") == "link" and
                   r.get("protocol") == "kernel" for r in routes4):
            raise ValueError("real broadcast route fixture missing")
        scope = {"__name__": "fixture"}
        exec(compile(expected("123-1", "a")["user-data"]["runcmd"][0][3], "fixture", "exec"), scope)
        scope["validate_routes"](routes4, routes6, expected_routes)
        legacy_routes = {(r.get("dst"), r.get("dev")) for r in routes4
                         if r.get("scope") == "link" and r.get("protocol") == "kernel"}
        if legacy_routes == expected_routes:
            raise ValueError("legacy predicate regression not reproduced")
        print("[PASS] real isolated kernel broadcast route regression reproduced and corrected")
    finally:
        run("netns", "delete", namespace)
    print("[PASS] disposable route namespace removed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["build", "self-test", "route-self-test"])
    parser.add_argument("nonce", nargs="?")
    parser.add_argument("output", nargs="?", type=Path)
    args = parser.parse_args()
    if args.mode == "route-self-test":
        route_self_test()
        return 0
    if args.mode == "self-test":
        return 0 if unittest.TextTestRunner(verbosity=2).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(Tests)).wasSuccessful() else 1
    if args.nonce is None or args.output is None:
        parser.error("nonce and output required")
    build(args.nonce, args.output.resolve())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
