"""P02.07B2: Windows two-link acceptance, synthetic UDP only, no saved capture."""
import argparse
import contextlib
from datetime import datetime, timezone
import ipaddress
import os
from pathlib import Path
import platform
import socket
import struct
import subprocess
import sys
import tempfile
import time
import zipfile

import verify as v

require, report, p01 = v.require, v.report, v.p01
PORT = 2425
HOST = "p02-iso-host-01"
LINUX = "p02-iso-linux"
IDENTITY = "p02-lab"
PRIVATE = tuple(ipaddress.IPv4Network(n) for n in
                ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"))


def scope(index, address, peer):
    require(0 < (index or 0) <= 4294967295, "explicit interface index required")
    iface = ipaddress.IPv4Interface(address or "")
    remote = ipaddress.IPv4Address(peer or "")
    require(str(iface) == address and 16 <= iface.network.prefixlen <= 30
            and any(iface.network.subnet_of(n) for n in PRIVATE), "private canonical subnet required")
    require(remote in iface.network and remote not in
            (iface.ip, iface.network.network_address, iface.network.broadcast_address)
            and iface.ip not in (iface.network.network_address, iface.network.broadcast_address),
            "distinct subnet hosts required")
    return iface, remote


def distinct(a_index, a, b_index, b):
    require(a_index != b_index and not a.network.overlaps(b.network), "two independent subnets required")


def local_address(index, iface):
    # Read-only; do not change routes, firewall or interface state.
    code = (
        "$ErrorActionPreference='Stop'; "
        f"$a=@(Get-NetIPAddress -InterfaceIndex {index} -AddressFamily IPv4 | "
        f"Where-Object {{ $_.IPAddress -eq '{iface.ip}' -and $_.PrefixLength -eq {iface.network.prefixlen}"
        " -and $_.AddressState -eq 'Preferred' -and -not $_.SkipAsSource }); "
        "if ($a.Count -ne 1) { exit 1 }; exit 0"
    )
    result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", code],
                            capture_output=True, timeout=15)
    require(result.returncode == 0, "selected local IPv4/index is not preferred")


def direct_routes(index, iface, peer):
    for remote in (peer, iface.network.broadcast_address):
        code = (
            "$ErrorActionPreference='Stop'; "
            f"$r=@(Find-NetRoute -RemoteIPAddress '{remote}' -LocalIPAddress '{iface.ip}'); "
            f"if ($r.Count -ne 2 -or @($r | Where-Object {{ $_.InterfaceIndex -ne {index} }}).Count -ne 0"
            f" -or @($r | Where-Object {{ $_.IPAddress -eq '{iface.ip}' }}).Count -ne 1"
            " -or @($r | Where-Object { $_.NextHop -eq '0.0.0.0' }).Count -ne 1) { exit 1 }; exit 0"
        )
        result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", code],
                                capture_output=True, timeout=15)
        require(result.returncode == 0, "probe route not direct on selected interface")


def probe_name(control):
    return "p02-iso-probe-control" if control else "p02-iso-probe-denied"


def entry(number, control):
    return f"1:{number}:{probe_name(control)}:{IDENTITY}:1:".encode("ascii")


def envelope(data, name):
    fields = data.split(b":", 5)
    return (len(fields) == 6 and fields[0] == b"1"
            and fields[2] == name.encode("ascii") and fields[3] == IDENTITY.encode("ascii"))


def udp_ipv4(packet):
    # Windows IPv4 raw sockets include the IPv4 header. Ignore non-UDP,
    # fragments, malformed lengths and all payloads other than the test marker.
    if len(packet) < 28 or packet[0] >> 4 != 4 or packet[9] != 17:
        return None
    ihl = (packet[0] & 15) * 4
    total, fragment = struct.unpack_from("!H2xH", packet, 2)
    if ihl < 20 or total > len(packet) or total < ihl + 8 or fragment & 0x3fff:
        return None
    source, destination, length = struct.unpack_from("!HHH", packet, ihl)
    if length < 8 or ihl + length != total:
        return None
    return (ipaddress.IPv4Address(packet[12:16]), ipaddress.IPv4Address(packet[16:20]),
            source, destination, packet[ihl + 8:total])


class Witness:
    def __init__(self, iface, peer, control):
        self.iface, self.peer, self.control = iface, peer, control
        self.unicast, self.broadcast = set(), set()
        self.egress = 0
        self.answers = 0
        self.expected = {entry(i, control): i for i in range(1, 9)}

    def observe(self, packet):
        decoded = udp_ipv4(packet)
        if decoded is None:
            return
        src, dst, sport, dport, data = decoded
        if sport != PORT or dport != PORT:
            return
        if src == self.peer and data in self.expected:
            if dst == self.iface.ip:
                self.unicast.add(self.expected[data])
            if dst == self.iface.network.broadcast_address:
                self.broadcast.add(self.expected[data])
        if envelope(data, HOST):
            self.egress += 1
            if src == self.iface.ip and dst == self.peer and data.split(b":", 5)[4] == b"3":
                self.answers += 1

    def verify(self):
        report(f"witness_unicast={len(self.unicast)} witness_broadcast={len(self.broadcast)} "
               f"candidate_packets={self.egress} candidate_answers={self.answers}")
        require(bool(self.unicast) and bool(self.broadcast), "excluded/positive stimulus not witnessed")
        if self.control:
            require(self.answers > 0, "selected-link answer not witnessed")
        else:
            require(self.egress == 0, "candidate datagram on excluded link")


@contextlib.contextmanager
def capture(iface):
    # RCVALL_IPLEVEL (3), not promiscuous NIC mode. No pcap or raw output;
    # only the explicitly authorized private IPv4 interface is bound.
    with socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_IP) as sock:
        sock.bind((str(iface.ip), 0))
        sock.ioctl(socket.SIO_RCVALL, 3)
        sock.settimeout(0.05)
        try:
            yield sock
        finally:
            sock.ioctl(socket.SIO_RCVALL, 0)


def drain(sock, witness):
    for _ in range(128):
        try:
            witness.observe(sock.recv(65535))
        except socket.timeout:
            break


@contextlib.contextmanager
def binaries(artifact):
    with tempfile.TemporaryDirectory(prefix="lanlink-p02-isolation-") as tmp:
        folder = Path(tmp)
        root = folder / "artifact"
        root.mkdir()
        p01.extract(artifact, v.DIGESTS[p01.TARGET], root)
        report(f"commit={v.COMMIT} run={v.RUN} target={p01.TARGET}")
        p01.checksums(root)
        logs = folder / "logs"
        logs.mkdir()
        env = p01.environment(logs)
        p01.provenance(root, env, v.COMMIT, v.RUN, "push")
        cli, daemon = root / "release" / p01.CLI, root / "release" / p01.DAEMON
        with v.daemon_session(cli, daemon, env, folder, []):
            v.snapshot(cli, env, "disabled")
        report("[PASS] local preflight, default disabled, owned stop and absence")
        yield cli, daemon, env, folder


def host_run(args, iface, peer, excluded, denied, control):
    with binaries(args.artifact) as (cli, daemon, env, folder):
        witness = Witness(excluded, denied, control)
        positive = False
        with capture(excluded) as sock:
            flags = ["--discover", str(args.index), str(iface), HOST, IDENTITY, "--ack-plaintext"]
            with v.daemon_session(cli, daemon, env, folder, flags):
                report("[READY] start corresponding Win10 probe now; window=60s")
                deadline = time.monotonic() + 60
                while time.monotonic() < deadline:
                    drain(sock, witness)
                    rows = v.snapshot(cli, env, "enabled")
                    for row in rows:
                        if control:
                            if v.matches(row, args.index, peer, probe_name(True), IDENTITY):
                                positive |= row.get("state") == "online"
                        else:
                            require(row.get("ipv4") != str(denied)
                                    and row.get("name_hex") != probe_name(False).encode().hex(),
                                    "excluded peer entered snapshot")
                            if v.matches(row, args.index, peer, LINUX, IDENTITY):
                                positive |= (row.get("state") == "online"
                                             and bool(witness.unicast) and bool(witness.broadcast))
                    if not control:
                        require(witness.egress == 0, "candidate datagram on excluded link")
                    time.sleep(0.15)
            # Observer remains active through graceful EXIT.
            until = time.monotonic() + 1
            while time.monotonic() < until:
                drain(sock, witness)
        witness.verify()
        require(positive, "selected-link online peer not observed")
        report("[PASS] selected-link online snapshot and witnessed packet assertions")
        if not control:
            report("[PASS] excluded peer absent and no candidate packets, including stop")


def probe_receive(sock, control):
    """Return (datagram, ICMP indication); never count ICMP as a UDP reply."""
    try:
        return sock.recvfrom(8192), False
    except socket.timeout:
        return None, False
    except ConnectionResetError as error:
        # Winsock recvfrom WSAECONNRESET on UDP can report an earlier ICMP
        # Port Unreachable. Only the negative probe expects that indication.
        # Continue the same bounded observation; all other errors fail closed.
        if not control and getattr(error, "winerror", None) == 10054:
            return None, True
        raise


def probe_run(args, iface, peer, control):
    # Verify candidate identity/absence before occupying the port ourselves.
    direct_routes(args.index, iface, peer)
    with binaries(args.artifact):
        pass
    sent = received = answers = unreachable = 0
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        sock.setsockopt(socket.IPPROTO_IP, socket.IP_TTL, 1)
        # Windows scoped ingress and egress, verified before sending.
        sock.setsockopt(socket.IPPROTO_IP, 28, struct.pack("=I", 1))  # IP_IFLIST
        sock.setsockopt(socket.IPPROTO_IP, 29, struct.pack("=I", args.index))  # IP_ADD_IFLIST
        sock.setsockopt(socket.IPPROTO_IP, 31, struct.pack("=I", socket.htonl(args.index)))
        require(sock.getsockopt(socket.IPPROTO_IP, 28) == 1
                and sock.getsockopt(socket.IPPROTO_IP, 33, 4) == struct.pack("=I", args.index)
                and sock.getsockopt(socket.IPPROTO_IP, 31, 4) == struct.pack("=I", args.index),
                "scoped socket option readback mismatch")
        sock.bind(("", PORT))
        sock.settimeout(0.1)
        for number in range(1, 9):
            data = entry(number, control)
            for destination in (peer, iface.network.broadcast_address):
                require(sock.sendto(data, (str(destination), PORT)) == len(data), "short UDP send")
                sent += 1
            deadline = time.monotonic() + 1
            if number == 8:
                deadline += 2
            while time.monotonic() < deadline:
                datagram, icmp = probe_receive(sock, control)
                if icmp:
                    unreachable += 1
                    if unreachable == 1:
                        report("[INFO] UDP receive WSAECONNRESET=10054; continuing bounded negative probe")
                if datagram is None:
                    continue
                data, source = datagram
                if source == (str(peer), PORT) or envelope(data, HOST):
                    received += 1
                    if source == (str(peer), PORT) and envelope(data, HOST) and data.split(b":", 5)[4] == b"3":
                        answers += 1
    report(f"sent={sent} candidate_received={received} candidate_answers={answers} "
           f"icmp_port_unreachable_indications={unreachable}")
    require(sent == 16, "incomplete stimuli")
    require(answers > 0 if control else received == 0, "unexpected selected/excluded reply result")
    report("[PASS] scoped synthetic UDP probe")


def execute(args):
    require(p01.WINDOWS and platform.machine().lower() in {"amd64", "x86_64"},
            "Windows x64 only; elevated host witness required")
    require(args.isolated_account and args.authorized_lab and args.ack_plaintext
            and os.environ.get("GITHUB_ACTIONS") != "true", "explicit private lab authorization required")
    iface, peer = scope(args.index, args.address, args.peer_ip)
    local_address(args.index, iface)
    if args.role == "host-isolated":
        excluded, denied = scope(args.excluded_index, args.excluded_address, args.excluded_peer)
        distinct(args.index, iface, args.excluded_index, excluded)
        local_address(args.excluded_index, excluded)
        host_run(args, iface, peer, excluded, denied, False)
    else:
        require(args.excluded_index is None and args.excluded_address is None
                and args.excluded_peer is None, "unexpected excluded interface arguments")
        if args.role == "host-control":
            host_run(args, iface, peer, iface, peer, True)
        else:
            probe_run(args, iface, peer, args.role == "probe-control")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("--role", required=True, choices=("host-control", "host-isolated",
                                                           "probe-control", "probe-isolated"))
    for key in ("isolated-account", "authorized-lab", "ack-plaintext"):
        parser.add_argument("--" + key, action="store_true")
    parser.add_argument("--index", type=int, required=True)
    parser.add_argument("--address", required=True)
    parser.add_argument("--peer-ip", required=True)
    parser.add_argument("--excluded-index", type=int)
    parser.add_argument("--excluded-address")
    parser.add_argument("--excluded-peer")
    args = parser.parse_args()
    started = time.monotonic()
    report("[START] " + datetime.now(timezone.utc).isoformat())
    rc = 1
    try:
        execute(args)
        rc = 0
    except (p01.Failure, KeyboardInterrupt, OSError, ValueError, KeyError,
            zipfile.BadZipFile, subprocess.SubprocessError) as error:
        report("[FAIL] " + (str(error) if isinstance(error, p01.Failure)
                           else type(error).__name__ + (f" winerror={error.winerror}"
                                if type(getattr(error, "winerror", None)) is int else "")
                                + " (details omitted)"))
    finally:
        report(f"[END] {datetime.now(timezone.utc).isoformat()} elapsed={time.monotonic()-started:.3f}s exit={rc}")
    return rc


if __name__ == "__main__":
    sys.exit(main())
