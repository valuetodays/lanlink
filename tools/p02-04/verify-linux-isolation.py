"""Private Linux namespace fixture. No host network changes or external traffic."""

import argparse
import datetime
import json
import os
from pathlib import Path
import select
import shutil
import signal
import socket
import subprocess
import sys
import time

PORT = 2425
SCRIPT = Path(__file__).resolve()
sys.path.insert(0, str(SCRIPT.parents[1] / "p03-05"))
import directional


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def run(*args):
    return subprocess.check_output(args, text=True, timeout=5)


def ip(*args):
    return run("ip", *args)


def namespace():
    return os.readlink("/proc/self/ns/net")


def empty_namespace():
    links = json.loads(ip("-j", "link", "show"))
    require([link["ifname"] for link in links] == ["lo"], "not a fresh namespace")
    require(not json.loads(ip("-j", "-4", "route", "show")), "unexpected route")


def command_line(process, command=None, timeout=5):
    if command is not None:
        process.stdin.write(command + "\n")
        process.stdin.flush()
    ready, _, _ = select.select([process.stdout], [], [], timeout)
    require(ready, "fixture subprocess response timed out")
    line = process.stdout.readline().strip()
    require(line, "fixture subprocess exited without response")
    return line


def start(*args):
    return subprocess.Popen(
        args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1
    )


def cleanup(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=2)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=2)
    process.stdin.close()
    process.stdout.close()


def receive_peer(sock, network, name, timeout):
    deadline = time.monotonic() + timeout
    own = ("1:1:" + name + ":host:1:").encode()
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("peer receive deadline")
        sock.settimeout(remaining)
        data, source = sock.recvfrom(8192)
        # Linux may deliver our own directed broadcast to our wildcard socket.
        if source != (network + ".2", PORT) or data != own:
            return data, source


def peer(network, name, host_ns):
    require(namespace() != host_ns, "peer namespace not isolated")
    empty_namespace()
    print("READY", flush=True)
    announcements = 0
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        for line in sys.stdin:
            command = line.strip()
            if command == "setup":
                ip("link", "set", "lo", "up")
                ip("address", "add", network + ".2/24", "broadcast", "+", "dev", "remote")
                ip("link", "set", "remote", "up")
                sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
                sock.bind(("", PORT))
                print("BOUND", flush=True)
            elif command == "entry":
                sock.sendto(
                    ("1:1:" + name + ":host:1:").encode(), (network + ".255", PORT)
                )
                print("SENT", flush=True)
            elif command in ("announce", "answer", "exit"):
                expected = {"announce": b"1", "answer": b"3", "exit": b"2"}[command]
                data, source = receive_peer(sock, network, name, 3)
                fields = data.split(b":", 5)
                require(source == (network + ".1", PORT), "unexpected egress source")
                require(
                    len(fields) == 6 and fields[0] == b"1"
                    and fields[2:4] == [b"fixture", b"host"]
                    and fields[4] == expected,
                    "unexpected discovery envelope",
                )
                print("RECEIVED", flush=True)
            elif command == "text-receive":
                for expected in (b"1:101:fixture:host:288:synthetic\0",
                                 b"1:102:fixture:host:33:201\0"):
                    data, source = receive_peer(sock, network, name, 3)
                    require(source == (network + ".1", PORT) and data == expected,
                            "unexpected native text egress")
                print("RECEIVED", flush=True)
            elif command == "text-send":
                for data in (b"1:201:allowed:host:288:synthetic\0",
                             b"1:202:allowed:host:33:101\0"):
                    sock.sendto(data, (network + ".1", PORT))
                print("SENT", flush=True)
            elif command == "session-exchange":
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == b"1:100:fixture:host:1:", "session ENTRY mismatch")
                sock.sendto(b"1:1:allowed:host:1:", (network + ".255", PORT))
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == b"1:101:fixture:host:3:", "session ANSENTRY mismatch")
                first, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and first == b"1:102:fixture:host:288:synthetic\0",
                        "session initial SENDMSG mismatch")
                # Deliberately do not send a valid ACK for the first packet.
                sock.sendto(b"1:200:allowed:host:33:999\0", (network + ".1", PORT))
                retry, source = receive_peer(sock, network, name, 4)
                require(source == (network + ".1", PORT) and retry == first,
                        "session retry changed wire bytes")
                sock.sendto(b"1:202:allowed:host:33:102\0", (network + ".1", PORT))
                for _ in range(2):
                    sock.sendto(b"1:201:allowed:host:288:peer-fixture\0", (network + ".1", PORT))
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == b"1:103:fixture:host:33:201\0", "session ACK mismatch")
                try:
                    receive_peer(sock, network, name, 0.4)
                except TimeoutError:
                    print("SESSION-PASS", flush=True)
                else:
                    raise RuntimeError("unexpected duplicate ACK or text datagram")
            elif command == "session-faults":
                def expect(expected, timeout=3):
                    data, source = receive_peer(sock, network, name, timeout)
                    require(source == (network + ".1", PORT) and data == expected,
                            "D2b unexpected egress or wire sequence")

                def send(data):
                    sock.sendto(data, (network + ".1", PORT))

                expect(b"1:100:fixture:host:1:")
                sock.sendto(b"1:1:allowed:host:1:", (network + ".255", PORT))
                expect(b"1:101:fixture:host:3:")
                lost = b"1:102:fixture:host:288:timeout\0"
                expect(lost)
                expect(b"1:103:fixture:host:288:barrier\0")
                for number in [301, 300, *range(302, 364)]:
                    send(f"1:{number}:allowed:host:32:batch\0".encode())
                overflow = b"1:364:allowed:host:288:overflow\0"
                send(overflow)
                send(b"1:500:allowed:host:33:103\0")
                # No ACK for the full queue, even though the overflow packet
                # requests one. The next expected datagram releases a slot.
                expect(b"1:104:fixture:host:32:released\0")
                send(overflow)
                expect(b"1:105:fixture:host:33:364\0")
                # Never ACK the lost message until its owner reports timeout.
                expect(lost, 4)
                expect(lost, 4)
                expect(b"1:106:fixture:host:32:timed-out\0", 4)
                send(b"1:501:allowed:host:33:102\0")
                send(b"1:365:allowed:host:32:witness\0")
                expect(b"1:107:fixture:host:288:revoke\0")
                send(b"1:400:allowed:host:2:")
                send(b"1:401:allowed:host:1:")
                expect(b"1:108:fixture:host:3:")
                send(b"1:366:allowed:host:288:after-reentry\0")
                send(b"1:502:allowed:host:33:107\0")
                # Wait beyond one retry interval; no old retry, new text, ACK
                # or implicit EXIT is permitted after the grant was revoked.
                try:
                    receive_peer(sock, network, name, 2.3)
                except TimeoutError:
                    print("SESSION-FAULTS-PASS", flush=True)
                else:
                    raise RuntimeError("D2b unexpected traffic after revocation")
            elif command in ("candidate-discover", "candidate-recovered-discover"):
                first = 4097 if command == "candidate-recovered-discover" else 1

                def expect(expected):
                    data, source = receive_peer(sock, network, name, 3)
                    require(source == (network + ".1", PORT) and data == expected,
                            "E3c2a unexpected candidate wire sequence")

                expect(f"1:{first}:fixture:host:1:".encode())
                text = b"1:201:allowed:host:288:peer-fixture\0"
                sock.sendto(text, (network + ".1", PORT))
                try:
                    receive_peer(sock, network, name, 0.4)
                except TimeoutError:
                    pass
                else:
                    raise RuntimeError("E3c2a pending candidate acknowledged text")
                sock.sendto(b"1:1:allowed:host:1:", (network + ".255", PORT))
                expect(f"1:{first + 1}:fixture:host:3:".encode())
                print("CANDIDATE-DISCOVERED", flush=True)
            elif command in ("candidate-text", "candidate-recovered-text"):
                number = 4099 if command == "candidate-recovered-text" else 3
                # The controller waits for explicit activation before this
                # one transmission, not merely the discovery response.
                sock.sendto(b"1:201:allowed:host:288:peer-fixture\0", (network + ".1", PORT))
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == f"1:{number}:fixture:host:33:201\0".encode(),
                        "E3c2a unexpected candidate ACK")
                print("CANDIDATE-ACK-PASS", flush=True)
            elif command in ("shared-submit", "shared-retries"):
                expected = ["1:4:fixture:host:8388896:桌面测试\0".encode(),
                            b"1:5:fixture:host:8388896:shared-cli\0"]
                while expected:
                    data, source = receive_peer(sock, network, name, 4)
                    require(source == (network + ".1", PORT) and data in expected,
                            "shared source, number or payload mismatch")
                    if command == "shared-submit":
                        require(data == expected[0], "shared initial order mismatch")
                    expected.remove(data)
                print("PAIR", flush=True)
            elif command == "shared-cli-ack":
                sock.sendto(b"1:202:allowed:host:33:5\0", (network + ".1", PORT))
                print("ACK-5", flush=True)
            elif command == "shared-barrier":
                sock.sendto(b"1:203:allowed:host:288:barrier\0", (network + ".1", PORT))
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == b"1:6:fixture:host:33:203\0", "shared barrier ACK mismatch")
                print("BARRIER", flush=True)
            elif command == "shared-desktop-ack":
                sock.sendto(b"1:204:allowed:host:33:4\0", (network + ".1", PORT))
                print("ACK-4", flush=True)
            elif command.startswith("e4e-"):
                import recovery
                print(recovery.peer(command, sock, (network + ".1", PORT)), flush=True)
            elif command.startswith("e4b-"):
                import multipage
                print(multipage.peer(command, sock, (network + ".1", PORT)), flush=True)
            elif command.startswith("fair-"):
                import fairness
                reply = fairness.peer(command, sock, (network + ".1", PORT),
                                      lambda: receive_peer(sock, network, name, 4))
                print(reply, flush=True)
            elif command.startswith("sample-"):
                direction, batch, index = command[7:].split(":")
                batch, index = int(batch), int(index)
                sustained = direction in ("loadin", "loadout")
                if sustained:
                    require(batch == 0 and 0 <= index <= 48, "bad resource sample")
                    direction = direction[4:]
                else:
                    require(0 <= batch < 3 and 0 <= index <= 10, "bad latency index")
                address = (network + ".1", PORT)
                first = 1 + 4096 * batch
                remote = 500 + index * 2
                number = first + 2 + index * 2
                if direction in ("streamout", "streamin"):
                    direction = direction[6:]
                    number = directional.packet(direction, batch, index)
                    if direction == "out":
                        # Existing wire encoder uses number + 1 for SENDMSG.
                        number -= 1
                        remote = 399 + index
                if sustained:
                    number += announcements
                if direction == "discover":
                    data, source = receive_peer(sock, network, name, 4)
                    require(source == address and data == f"1:{first}:fixture:host:1:".encode(),
                            "latency journal range mismatch")
                    sock.sendto(b"1:1:allowed:host:1:", (network + ".255", PORT))
                    expected = f"1:{first + 1}:fixture:host:3:".encode()
                elif direction == "in":
                    sock.sendto(f"1:{remote}:allowed:host:288:probe-in-{index}\0".encode(), address)
                    expected = f"1:{number}:fixture:host:33:{remote}\0".encode()
                else:
                    require(direction == "out", "invalid latency direction")
                    expected = f"1:{number + 1}:fixture:host:8388896:测量-{index}\0".encode()
                data, source = receive_peer(sock, network, name, 4)
                if sustained:
                    # The 30-second ENTRY shares the persistent sequence with text.
                    current = number + int(direction == "out")
                    if data == f"1:{current}:fixture:host:1:".encode():
                        require(source == address and announcements == 0, "unexpected ENTRY")
                        announcements += 1
                        print(f"E4f periodic ENTRY packet={current} before={direction}-{index}",
                              file=sys.stderr, flush=True)
                        number += 1
                        expected = expected.replace(f"1:{current}:".encode(),
                                                    f"1:{current+1}:".encode(), 1)
                        data, source = receive_peer(sock, network, name, 4)
                    if index == 48 and direction == "out":
                        require(announcements == 1, "missing periodic ENTRY")
                require(source == address and data == expected, "latency datagram mismatch")
                if direction == "out":
                    sock.sendto(f"1:{remote + 1}:allowed:host:33:{number + 1}\0".encode(), address)
                print("MATCH", flush=True)
            elif command == "cli-outbound":
                data, source = receive_peer(sock, network, name, 4)
                expected = "1:4:fixture:host:8388896:辅助入口\n多行\0".encode("utf-8")
                require(source == (network + ".1", PORT) and data == expected,
                        "C2c CLI source, number, flags or payload mismatch")
                sock.sendto(b"1:202:allowed:host:33:4\0", (network + ".1", PORT))
                print("CLI-WIRE-PASS", flush=True)
            elif command == "desktop-outbound":
                data, source = receive_peer(sock, network, name, 3)
                expected = "1:4:fixture:host:8388896:桌面测试\0".encode("utf-8")
                require(source == (network + ".1", PORT) and data == expected,
                        "C1c Desktop SENDMSG source, flags, number or UTF-8 mismatch")
                sock.sendto(b"1:202:allowed:host:33:4\0", (network + ".1", PORT))
                print("DESKTOP-WIRE-PASS", flush=True)
            elif command == "desktop-keyboard":
                data, source = receive_peer(sock, network, name, 3)
                expected = "1:5:fixture:host:8388896:第二条\n中文\0".encode("utf-8")
                require(source == (network + ".1", PORT) and data == expected,
                        "C1d keyboard SENDMSG source, number or multiline UTF-8 mismatch")
                sock.sendto(b"1:203:allowed:host:33:5\0", (network + ".1", PORT))
                print("KEYBOARD-WIRE-PASS", flush=True)
            elif command == "desktop-pair":
                for number, body in [(6, "first"), (7, "second")]:
                    data, source = receive_peer(sock, network, name, 3)
                    expected = f"1:{number}:fixture:host:8388896:{body}\0".encode()
                    require(source == (network + ".1", PORT) and data == expected,
                            "06B unexpected consecutive SENDMSG")
                sock.sendto(b"1:204:allowed:host:33:7\0", (network + ".1", PORT))
                print("ACK-7", flush=True)
            elif command == "desktop-first-ack":
                sock.sendto(b"1:205:allowed:host:33:6\0", (network + ".1", PORT))
                print("ACK-6", flush=True)
            elif command == "desktop-retry":
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == "1:8:fixture:host:8388896:retry-测试\0".encode(),
                        "06C unexpected explicit retry")
                sock.sendto(b"1:206:allowed:host:33:8\0", (network + ".1", PORT))
                print("ACK-8", flush=True)
            elif command == "ipc-outbound":
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == b"1:4:fixture:host:288:ipc-fixture\0",
                        "B2c2 SENDMSG source, number or payload mismatch")
                sock.sendto(b"1:202:allowed:host:33:4\0", (network + ".1", PORT))
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == b"1:5:fixture:host:2:", "B2c2 EXIT mismatch")
                print("IPC-WIRE-PASS", flush=True)
            elif command == "candidate-revoke":
                sock.sendto(b"1:400:allowed:host:2:", (network + ".1", PORT))
                print("SENT", flush=True)
            elif command == "candidate-stimulus":
                sock.sendto(
                    ("1:201:" + name + ":host:288:peer-fixture\0").encode(),
                    (network + ".1", PORT),
                )
                print("SENT", flush=True)
            elif command in ("candidate-exit", "candidate-recovered-exit"):
                number = 4100 if command == "candidate-recovered-exit" else 4
                data, source = receive_peer(sock, network, name, 3)
                require(source == (network + ".1", PORT)
                        and data == f"1:{number}:fixture:host:2:".encode(), "candidate EXIT mismatch")
                print("CANDIDATE-EXIT-PASS", flush=True)
            elif command == "text-negative":
                sock.sendto(b"1:203:allowed:host:32:broadcast\0", (network + ".255", PORT))
                sock.sendto(b"x" * 65000, (network + ".1", PORT))
                # Consume our own directed broadcast before later discovery checks.
                sock.settimeout(2)
                data, source = sock.recvfrom(8192)
                require(data == b"1:203:allowed:host:32:broadcast\0"
                        and source == (network + ".2", PORT), "broadcast stimulus failed")
                print("SENT", flush=True)
            elif command == "quiet":
                try:
                    receive_peer(sock, network, name, 0.4)
                except TimeoutError:
                    print("QUIET", flush=True)
                else:
                    raise RuntimeError("unexpected datagram on unselected link")
            else:
                raise RuntimeError("invalid fixture command")


def add_peer(processes, local, network, name, host_ns):
    child = start("unshare", "--net", "--", sys.executable, str(SCRIPT),
                  "--peer", network, name, host_ns)
    processes.append(child)
    require(command_line(child) == "READY", "peer did not start")
    ip("link", "add", local, "type", "veth", "peer", "name", "remote")
    ip("link", "set", "remote", "netns", str(child.pid))
    ip("address", "add", network + ".1/24", "broadcast", "+", "dev", local)
    ip("link", "set", local, "up")
    require(command_line(child, "setup") == "BOUND", "peer did not bind")
    return child


def start_probe(processes, binary, host_ns):
    probe = start(str(binary), namespace(), host_ns)
    processes.append(probe)
    require(command_line(probe) == "READY", "native discovery bind failed")
    return probe


def verify(binary, host_ns):
    require(namespace() != host_ns, "host network namespace refused")
    empty_namespace()
    processes = []
    try:
        ip("link", "set", "lo", "up")
        allowed = add_peer(processes, "chosen", "192.0.2", "allowed", host_ns)
        denied = add_peer(processes, "excluded", "198.51.100", "excluded", host_ns)
        require(not json.loads(ip("-j", "route", "show", "default")), "default route refused")
        text_probe = start(str(binary), namespace(), host_ns, "--text")
        processes.append(text_probe)
        require(command_line(text_probe) == "READY", "native text bind failed")
        require(command_line(text_probe, "send") == "SENT", "native text send failed")
        require(command_line(allowed, "text-receive") == "RECEIVED", "text or ACK missing")
        require(command_line(denied, "quiet") == "QUIET", "text leaked")
        require(command_line(allowed, "text-send") == "SENT", "text ingress stimulus failed")
        require(command_line(text_probe, "receive") == "RECEIVED", "text metadata mismatch")
        require(command_line(denied, "text-send") == "SENT", "excluded text stimulus failed")
        require(command_line(allowed, "text-negative") == "SENT", "negative text stimulus failed")
        require(command_line(text_probe, "reject") == "REJECTED", "text rejection failed")
        ip("route", "add", "192.0.2.2/32", "via", "192.0.2.254", "dev", "chosen")
        routes = json.loads(ip("-j", "route", "get", "192.0.2.2", "from", "192.0.2.1",
                               "oif", "chosen"))
        require(len(routes) == 1 and routes[0].get("gateway") == "192.0.2.254"
                and routes[0].get("dev") == "chosen", "gateway route stimulus not observed")
        require(command_line(text_probe, "route-failure") == "REVOKED", "bad route accepted")
        ip("route", "del", "192.0.2.2/32", "via", "192.0.2.254", "dev", "chosen")
        require(command_line(text_probe, "revoked") == "REVOKED", "text revocation not sticky")
        require(command_line(allowed, "quiet") == "QUIET", "revoked text emitted")
        require(command_line(denied, "quiet") == "QUIET", "revoked text leaked")
        cleanup(text_probe)
        processes.remove(text_probe)
        print("[PASS] real scoped SENDMSG/RECVMSG, negative ingress/egress, route revocation", flush=True)
        probe = start_probe(processes, binary, host_ns)

        require(command_line(probe, "poll") == "PEERS 0 0", "unexpected initial peer")
        require(command_line(allowed, "announce") == "RECEIVED", "ENTRY not received")
        require(command_line(denied, "quiet") == "QUIET", "ENTRY leaked")
        print("[PASS] real directed ENTRY and selected source/port", flush=True)

        # Capture only the synthetic test marker, never store packet bytes.
        with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3)) as observer:
            observer.bind(("excluded", 0))
            observer.settimeout(0.2)
            require(command_line(denied, "entry") == "SENT", "negative stimulus failed")
            deadline = time.monotonic() + 3
            while True:
                require(time.monotonic() < deadline, "negative stimulus not observed")
                try:
                    frame = observer.recv(65535)
                except TimeoutError:
                    continue
                if b"1:1:excluded:host:1:" in frame:
                    break
        require(command_line(allowed, "entry") == "SENT", "positive stimulus failed")
        deadline = time.monotonic() + 3
        while True:
            result = command_line(probe, "poll")
            if result == "PEERS 1 1":
                break
            require(result == "PEERS 0 0", "unauthorized peer observed")
            require(time.monotonic() < deadline, "authorized peer not observed")
            time.sleep(0.02)
        require(command_line(allowed, "answer") == "RECEIVED", "ANSENTRY not received")
        require(command_line(denied, "quiet") == "QUIET", "unexpected excluded reply")
        require(command_line(probe, "poll") == "PEERS 1 1", "excluded peer observed")
        print("[PASS] real ingress, ANSENTRY and excluded-link negative stimulus", flush=True)

        require(command_line(probe, "stop") == "STOPPED", "graceful stop failed")
        require(command_line(allowed, "exit") == "RECEIVED", "EXIT not received")
        require(command_line(denied, "quiet") == "QUIET", "EXIT leaked")
        # Bind while the first process is still alive: proves socket release.
        next_probe = start_probe(processes, binary, host_ns)
        print("[PASS] real EXIT and immediate port rebind", flush=True)
        require(command_line(next_probe, "poll") == "PEERS 0 0", "unexpected new peer")
        require(command_line(allowed, "announce") == "RECEIVED", "new ENTRY not received")
        require(command_line(allowed, "entry") == "SENT", "new positive stimulus failed")
        deadline = time.monotonic() + 3
        while True:
            result = command_line(next_probe, "poll")
            if result == "PEERS 1 1":
                break
            require(result == "PEERS 0 0", "unexpected new peer state")
            require(time.monotonic() < deadline, "new peer not observed")
            time.sleep(0.02)
        require(command_line(allowed, "answer") == "RECEIVED", "new answer not received")
        ip("link", "set", "chosen", "down")
        require(command_line(next_probe, "poll") == "REVOKED", "topology change not revoked")
        ip("link", "set", "chosen", "up")
        require(command_line(next_probe, "poll") == "REVOKED", "revocation was not sticky")
        require(command_line(allowed, "quiet") == "QUIET", "revoked session emitted packet")
        require(command_line(denied, "quiet") == "QUIET", "revoked session leaked packet")
        start_probe(processes, binary, host_ns)
        print("[PASS] topology revocation, no implicit recovery, immediate port rebind", flush=True)
    finally:
        for process in reversed(processes):
            cleanup(process)


def verify_session(binary, host_ns, faults=False):
    require(namespace() != host_ns, "host network namespace refused")
    empty_namespace()
    processes = []
    try:
        ip("link", "set", "lo", "up")
        allowed = add_peer(processes, "chosen", "192.0.2", "allowed", host_ns)
        denied = add_peer(processes, "excluded", "198.51.100", "excluded", host_ns)
        require(not json.loads(ip("-j", "-4", "route", "show", "default")),
                "default route refused")
        # Start the peer script before the first real discovery announcement.
        allowed.stdin.write("session-faults\n" if faults else "session-exchange\n")
        allowed.stdin.flush()
        env = os.environ.copy()
        env["LANLINK_D2_NETNS"] = namespace()
        env["LANLINK_D2_HOST_NETNS"] = host_ns
        result = subprocess.run(
            [str(binary), "--exact",
             ("discovery_session::tests::native_text_session_faults_in_private_namespace"
              if faults else
              "discovery_session::tests::native_text_session_roundtrip_in_private_namespace"),
             "--ignored", "--nocapture"],
            env=env, capture_output=True, text=True, timeout=25 if faults else 15,
        )
        print(result.stdout, end="", flush=True)
        if result.stderr:
            print(result.stderr, end="", file=sys.stderr, flush=True)
        stage = "D2b" if faults else "D2a"
        marker = ("[PASS] D2b NativeUdp queue overflow late ACK and peer revocation"
                  if faults else
                  "[PASS] D2a NativeUdp session ACK retry duplicate and port release")
        require(result.returncode == 0
                and "1 passed; 0 failed; 0 ignored" in result.stdout
                and marker in result.stdout,
                f"exact {stage} native session test did not pass")
        expected = "SESSION-FAULTS-PASS" if faults else "SESSION-PASS"
        require(command_line(allowed) == expected, "peer wire assertions failed")
        require(command_line(denied, "quiet") == "QUIET", "session traffic leaked")
        print(f"[PASS] {stage} isolated peer wire assertions and excluded link quiet", flush=True)
    finally:
        for process in reversed(processes):
            cleanup(process)


def cli(binary, *args, code=0):
    result = subprocess.run([str(binary), *args], capture_output=True, text=True,
                            timeout=10)
    require(result.returncode == code, "unexpected CLI exit status")
    if code == 0:
        require(not result.stderr, "unexpected CLI stderr")
        return json.loads(result.stdout)
    require(not result.stdout, "failed CLI emitted result")
    return json.loads(result.stderr)


def snapshot(binary, discovery, total):
    result = cli(binary, "users", "--json")
    require(result["ok"] and result["discovery"] == discovery
            and result["total"] == total and len(result["peers"]) == total,
            "unexpected discovery snapshot")
    return result["peers"]


def frame(sock):
    def exact(length):
        data = b""
        while len(data) < length:
            chunk = sock.recv(length - len(data))
            require(chunk, "unexpected IPC EOF")
            data += chunk
        return data
    length = int.from_bytes(exact(4), "big")
    require(0 < length <= 65536, "invalid IPC length")
    return json.loads(exact(length))


def subscribe(sock):
    sock.settimeout(5)
    sock.connect("/tmp/lanlink-0/v1.sock")
    data = json.dumps({"v": 1, "kind": "request", "request_id": "lab",
                       "method": "subscribe", "params": {}}).encode()
    sock.sendall(len(data).to_bytes(4, "big") + data)
    ack = frame(sock)
    require(ack["ok"] and ack["kind"] == "response" and ack["request_id"] == "lab",
            "subscription not acknowledged")
    return ack["result"]["subscription_id"]


def wait_disabled(binary):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        result = cli(binary, "users", "--json")
        if result["discovery"] == "disabled":
            require(result["total"] == 0 and result["peers"] == [],
                    "revoked snapshot not empty")
            return
        time.sleep(0.05)
    raise RuntimeError("daemon discovery not revoked")


def verify_daemon(release, host_ns, host_mount):
    # Mount only in a fresh, non-propagating mount namespace. The production
    # Unix socket path is deliberately fixed, not configurable by the test.
    require(namespace() != host_ns, "host networking refused")
    require(os.readlink("/proc/self/ns/mnt") != host_mount, "host mounts refused")
    require(os.geteuid() == 0, "mapped root required")
    empty_namespace()
    require(not any(str(path).startswith("/tmp/") for path in (SCRIPT, release)),
            "fixture binaries must be outside private tmpfs")
    # Refuse shared mounts even if called with forged namespace arguments.
    require(not any("shared:" in line.split(" - ", 1)[0]
                    for line in Path("/proc/self/mountinfo").read_text().splitlines()),
            "shared mount propagation refused")
    before = os.stat("/tmp")
    run("mount", "-t", "tmpfs", "-o", "mode=1777,nosuid,nodev", "tmpfs", "/tmp")
    after = os.stat("/tmp")
    require((before.st_dev, before.st_ino) != (after.st_dev, after.st_ino)
            and after.st_uid == 0 and after.st_mode & 0o7777 == 0o1777
            and not Path("/tmp/lanlink-0").exists(), "IPC namespace not fresh")
    for key in list(os.environ):
        if key.startswith("LANLINK_"):
            del os.environ[key]
    os.environ["LANLINK_LOG_DIR"] = "/tmp/fixture-logs"
    os.environ["LANLINK_LOG_LEVEL"] = "INFO"
    # The caller explicitly selects the verified downloaded Release directory.
    # No fallback to target/release or PATH.
    daemon = (release / "lanlink-daemon").resolve(strict=True)
    client = (release / "lanlink").resolve(strict=True)
    processes = []
    try:
        ip("link", "set", "lo", "up")
        allowed = add_peer(processes, "chosen", "192.0.2", "allowed", host_ns)
        denied = add_peer(processes, "excluded", "198.51.100", "excluded", host_ns)
        require(not json.loads(ip("-j", "-4", "route", "show", "default")),
                "default route refused")
        index = json.loads(ip("-j", "link", "show", "dev", "chosen"))[0]["ifindex"]
        args = [str(daemon), "--foreground", "--discover", str(index),
                "192.0.2.1/24", "fixture", "host", "--ack-plaintext"]

        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as occupied:
            occupied.bind(("", PORT))
            failed = subprocess.run(args, capture_output=True, text=True, timeout=10)
            require(failed.returncode == 1 and not failed.stdout
                    and failed.stderr.strip() == "Error: discovery UDP port unavailable.",
                    "UDP conflict not rejected distinctly")
        require(not Path("/tmp/lanlink-0/v1.sock").exists(), "IPC leaked after conflict")
        require(cli(client, "status", "--json", code=3)["error"] == "NOT_RUNNING",
                "daemon unexpectedly running after conflict")
        require(command_line(allowed, "quiet") == "QUIET", "conflict sent ENTRY")
        require(command_line(denied, "quiet") == "QUIET", "conflict leaked ENTRY")
        print("[PASS] D3b UDP conflict, no READY, IPC release", flush=True)

        def start_daemon():
            child = start(*args)
            processes.append(child)
            require(command_line(child) == "READY", "daemon not ready")
            require(command_line(allowed, "announce") == "RECEIVED", "ENTRY missing")
            require(command_line(denied, "quiet") == "QUIET", "ENTRY leaked")
            snapshot(client, "enabled", 0)
            return child

        first = start_daemon()
        # Explicit ACK avoids racing publication against subscription setup.
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sub:
            sub_id = subscribe(sub)
            with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3)) as observer:
                observer.bind(("excluded", 0))
                observer.settimeout(0.2)
                require(command_line(denied, "entry") == "SENT", "excluded stimulus failed")
                deadline = time.monotonic() + 3
                while True:
                    require(time.monotonic() < deadline, "excluded stimulus not observed")
                    try:
                        raw = observer.recv(65535)
                    except TimeoutError:
                        continue
                    if b"1:1:excluded:host:1:" in raw:
                        break
            require(command_line(allowed, "entry") == "SENT", "allowed stimulus failed")
            require(command_line(allowed, "answer") == "RECEIVED", "ANSENTRY missing")
            require(command_line(denied, "quiet") == "QUIET", "reply leaked")
            event = frame(sub)
            key = {"interface_scope": index, "ipv4": "192.0.2.2", "port": PORT,
                   "name_hex": b"allowed".hex(), "host_hex": b"host".hex()}
            require(event["type"] == "peer.discovered" and event["subscription_id"] == sub_id
                    and event["data"] == key, "unexpected native discovery event")
            peers = snapshot(client, "enabled", 1)
            require(all(peers[0][k] == v for k, v in key.items())
                    and peers[0]["state"] == "online", "snapshot/event mismatch")
            print("[PASS] D3b real ENTRY/ANSENTRY, CLI snapshot, native event, excluded link quiet",
                  flush=True)
            ip("link", "set", "chosen", "down")
            wait_disabled(client)
            require(sub.recv(1) == b"", "old subscription survived revocation")
            ip("link", "set", "chosen", "up")
            snapshot(client, "disabled", 0)
            require(cli(client, "status", "--json")["state"] == "running",
                    "daemon stopped after revoke")
            # While the daemon remains alive its discovery socket must be free.
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as released:
                released.bind(("", PORT))
            require(command_line(allowed, "entry") == "SENT", "post-revoke stimulus failed")
            require(command_line(allowed, "quiet") == "QUIET", "revoked source replied")
            require(command_line(denied, "quiet") == "QUIET", "revoked source leaked")
            snapshot(client, "disabled", 0)
            require(cli(client, "stop", "--json")["state"] == "stopped", "IPC stop failed")
            require(first.wait(timeout=5) == 0, "revoked daemon exit failed")
            require(command_line(allowed, "quiet") == "QUIET", "revoked daemon emitted EXIT")
        print("[PASS] D3b topology revoke, old subscription EOF, sticky disabled, UDP release",
              flush=True)

        second = start_daemon()
        require(cli(client, "stop", "--json")["state"] == "stopped", "normal stop failed")
        require(second.wait(timeout=5) == 0, "normal daemon exit failed")
        require(command_line(allowed, "exit") == "RECEIVED", "normal EXIT missing")
        require(command_line(denied, "quiet") == "QUIET", "EXIT leaked")
        third = start_daemon()
        third.send_signal(signal.SIGINT)
        require(third.wait(timeout=5) == 0, "SIGINT daemon exit failed")
        require(command_line(allowed, "exit") == "RECEIVED", "SIGINT EXIT missing")
        require(command_line(denied, "quiet") == "QUIET", "SIGINT EXIT leaked")
        require(not Path("/tmp/lanlink-0/v1.sock").exists(), "IPC leaked after SIGINT")
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as released:
            released.bind(("", PORT))
        logs = "".join(path.read_text() for path in Path("/tmp/fixture-logs").glob("*.log"))
        require("event=discovery_revoked" in logs and "event=discovery_port_occupied" in logs,
                "missing fixed diagnostic events")
        require("192.0.2." not in logs and "198.51.100." not in logs
                and "name_hex" not in logs and "1:1:allowed:host" not in logs,
                "network input leaked into logs")
        print("[PASS] D3b explicit rebind, IPC stop, SIGINT EXIT, cleanup, redacted logs", flush=True)
    finally:
        for process in reversed(processes):
            cleanup(process)


def candidate_active_prefix(child, timeout=5, marker=b"E3C2A_ACTIVE\n"):
    # No buffered reads precede communicate(); retain all bytes consumed
    # here so the exact test result and fixture markers remain auditable.
    deadline = time.monotonic() + timeout
    prefix = b""
    while marker not in prefix:
        remaining = deadline - time.monotonic()
        require(remaining > 0, "candidate activation marker timed out")
        ready, _, _ = select.select([child.stdout], [], [], remaining)
        require(bool(ready), "candidate activation marker timed out")
        chunk = os.read(child.stdout.fileno(), 4096)
        require(bool(chunk), "candidate exited before activation marker")
        prefix += chunk
        require(len(prefix) <= 16384, "candidate activation output limit exceeded")
    return prefix.decode("utf-8")


def measure_text(client, scope, env, processes, allowed, denied, root, launch, stopped, run_checked,
                 *, timed, poll_ms=None, resource_run=False):
    sys.path.insert(0, str(SCRIPT.parents[1] / "p03-05"))
    import poll_stats
    from resource_review import TextWindow
    from send_timing import breakdown, decode
    from stability_stats import summary

    def read_state():
        output = run_checked([*client, "textstatus", "--json"])
        return json.loads(output)

    def spawn(*args):
        child = subprocess.Popen([*client, *args], env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        processes.append(child)
        return child

    def wire(direction, batch, index):
        if separate and direction != "discover":
            direction = "stream" + direction
        if resource_run and direction != "discover":
            direction = "load" + direction
        reply = command_line(allowed, f"sample-{direction}:{batch}:{index}", timeout=6)
        require(reply == "MATCH", "latency peer check failed")

    def receive(reader, epoch, index):
        require(select.select([reader.stdout], [], [], 4)[0], "missing inbound event")
        event = json.loads(reader.stdout.readline())
        require(event["type"] == "text.received" and event["data"]["session"] == epoch
                and event["data"]["packet_number"] == 500 + 2 * index
                and event["data"]["body"] == f"probe-in-{index}", "inbound mismatch")

    def revoke():
        require(command_line(allowed, "candidate-revoke") == "SENT", "missing revocation")

    label = "P03.05C" if timed else "P03.05B2"
    if resource_run:
        label = "P03.05E4f"
    idle, disconnect_ns = [], []
    if poll_ms is not None:
        label = "P03.05D"
        if poll_ms == "activity":
            label = "P03.05E3b-cli"
    separate = "LANLINK_E3_FIRST" in os.environ
    if separate:
        repeat = int(os.environ["LANLINK_E3_FIRST"])
        periods, cold = [], {"out": [], "in": []}
        require(poll_ms in (10, 50, "activity") and not timed, "invalid E3c1 CLI policy")
        label = "P03.05E3c1-cli"
    inbox_ns, outbox_ns, rows = [], [], []
    target = f"{scope}/192.0.2.2:2425/616c6c6f776564/686f7374"
    start = time.monotonic()
    result = dict(start_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(), exit=1)
    if poll_ms is not None:
        if poll_ms == "activity":
            result["policy"] = "activity"
        else:
            result["interval_ms"] = poll_ms
    print("[START]", label, result["start_utc"], flush=True)
    try:
        for batch in range(1 if resource_run else 3):
            # Each journal reopen advances the epoch by one, unlike the packet range.
            epoch = str(batch + 1)
            server = launch()
            wire("discover", batch, 0)
            require(read_state() == {"ok": True, "state": "pending", "session": None},
                    "unexpected implicit text activation")
            if resource_run:
                window = TextWindow(server)
            listener = spawn("listentext", "--jsonl")
            deadline = time.monotonic() + 4
            while read_state() != {"ok": True, "state": "active", "session": epoch}:
                require(listener.poll() is None and time.monotonic() < deadline,
                        "latency listener activation failed")
                time.sleep(0.02)
            readers = [listener]
            if poll_ms is not None:
                readers.append(spawn("listentext", "--jsonl"))
            print(f"[PASS] {label} epoch={epoch} first_packet={1 + 4096 * batch}", flush=True)
            require(command_line(denied, "candidate-stimulus") == "SENT"
                    and command_line(denied, "quiet") == "QUIET", "excluded traffic")

            def one(direction, index):
                if direction == "in":
                    tick = time.monotonic_ns()
                    wire("in", batch, index)
                    for reader in readers:
                        receive(reader, epoch, index)
                    elapsed = time.monotonic_ns() - tick
                    if index:
                        inbox_ns.append(elapsed)
                    elif separate:
                        cold["in"].append(elapsed)
                    return
                before = time.monotonic_ns()
                sender = spawn("sendtext", "--subscribe", "--stdin", "--json", "--to", target)
                sender.stdin.write(f"测量-{index}".encode())
                sender.stdin.close()
                wire("out", batch, index)
                require(sender.wait(timeout=5) == 0, "send process failed")
                diagnostic = sender.stderr.read()
                require((timed or not diagnostic)
                        and json.loads(sender.stdout.read()) == {
                            "accepted": True, "session": epoch, "sequence": str(index + 1),
                            "status": "ack_matched",
                        }, "outbound mismatch")
                elapsed_ns = time.monotonic_ns() - before
                if timed:
                    row = decode(diagnostic, elapsed_ns)
                    if index:
                        rows.append(row)
                if index:
                    outbox_ns.append(elapsed_ns)
                elif separate:
                    cold["out"].append(elapsed_ns)

            if separate:
                periods.append(directional.stream(repeat, batch, one))
            else:
                period = 0.75 if resource_run else 0.60
                for index in range(49 if resource_run else 11):
                    if resource_run and index == 1:
                        window.start()
                    if index == 1 and poll_ms is not None:
                        # Both readers consumed the warm-up event.
                        idle.append(poll_stats.idle_window(server))
                    tick = time.monotonic_ns()
                    one("in", index)
                    one("out", index)
                    # No catch-up. ACKs and sends share the original peer budget.
                    time.sleep(max(0, period - (time.monotonic_ns() - tick) / 1_000_000_000))
                    if resource_run and index and index % 8 == 0:
                        window.record()
                if resource_run:
                    result.update(window.finish())
            if poll_ms is not None:
                disconnect_ns.append(poll_stats.revoke_both(readers, revoke))
            else:
                revoke()
            for reader in readers:
                require(reader.wait(timeout=5) == 12 and not reader.stdout.read()
                        and json.loads(reader.stderr.read())["error"] == "DISCONNECTED",
                        "extra inbound event or wrong disconnect")
            require(read_state()["state"] == "closed", "text session not closed")
            if resource_run:
                result.update(drained=window.drain())
            run_checked([*client, "stop", "--json"])
            stopped(server)
            require(command_line(allowed, "quiet") == "QUIET", "post-revoke traffic")
        logs = b"".join(p.read_bytes() for p in (root / "tmp/server-logs").glob("*.log"))
        require(b"text_revoked" in logs and b"command_completed" in logs
                and b"probe-in-" not in logs and "测量-".encode() not in logs
                and b"192.0.2." not in logs and b"616c6c6f776564" not in logs, "log privacy")
        expected_count = 48 if resource_run else 30
        require(len(inbox_ns) == len(outbox_ns) == expected_count, "incomplete sample")
        if timed:
            result.update(breakdown(rows, outbox_ns))
        if separate:
            require(len(disconnect_ns) == 3 and min(disconnect_ns) > 0, "missing dual revoke")
            result.update(directional.report(repeat, periods, cold))
            result.update(sent_ns=outbox_ns, received_ns=inbox_ns, disconnect_ns=disconnect_ns,
                          subscribers=2)
        elif poll_ms is not None:
            result.update(poll_stats.report(idle, disconnect_ns, inbox_ns, outbox_ns))
        result.update(inbound=summary(v / 1_000_000_000 for v in inbox_ns),
                      outbound=summary(v / 1_000_000_000 for v in outbox_ns),
                      exit=0)
    finally:
        result.update(inbound_completed=len(inbox_ns), outbound_completed=len(outbox_ns),
                      end_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                      elapsed_seconds=round(time.monotonic() - start, 3))
        print("[END]", label, json.dumps(result, sort_keys=True), flush=True)


def measure_desktop(client, desktop, scope, env, processes, allowed, denied, root,
                    launch, stopped, run_checked):
    sys.path.insert(0, str(SCRIPT.parents[1] / "p03-05"))
    from desktop_latency import report, sample
    cadence = os.environ["LANLINK_E1_MS"]
    worker = cadence in ("receive", "reply", "ack", "receive-ack")
    native = worker or cadence in ("native", "append")
    require(native or cadence in ("10", "100"), "invalid frame cadence")
    stage = "P03.05E1b" if native else "P03.05E1a2"
    if cadence == "append":
        stage = "P03.05E2a"
    elif worker:
        stage = f"P03.05E2b-{cadence}"
    interval = os.environ.get("LANLINK_E3_POLL")
    if interval is not None:
        import desktop_poll
        policy = "activity" if interval == "activity" else int(interval)
        require((policy, cadence) in desktop_poll.activity_matrix(None),
                "invalid E3a matrix cell")
        stage = f"P03.05E3a-{interval}-{cadence}"
        if policy == "activity":
            stage = "P03.05E3b-activity"
        windows, waits, first = [], [], []
        active, recovered, updates = [], [], []
    separate = "LANLINK_E3_FIRST" in os.environ
    if separate:
        repeat = int(os.environ["LANLINK_E3_FIRST"])
        periods, cold = [], {"out": [], "in": []}
        require(interval in ("10", "50", "activity") and cadence == "receive-ack",
                "invalid E3c1 Desktop policy")
        stage = "P03.05E3c1-desktop"
    tracking = not separate and interval is not None and cadence == "receive-ack"
    label = "E1b" if native else "E1a"

    def state():
        return json.loads(run_checked([*client, "textstatus", "--json"]))

    def wire(direction, batch, index):
        if separate and direction != "discover":
            direction = "stream" + direction
        require(command_line(allowed, f"sample-{direction}:{batch}:{index}", timeout=6)
                == "MATCH", "Desktop latency peer check failed")

    # Only expose the owned IPC directory from the chroot into the existing
    # private tmpfs. The Desktop test stays outside chroot to retain its
    # original namespace/mount/route refusal checks; no host path is mounted.
    endpoint = Path("/tmp/lanlink-0")
    source = root / "tmp/lanlink-0"
    received, sent = [], []
    started = time.monotonic()
    result = dict(start_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(), exit=1)
    print("[START]", stage, result["start_utc"], flush=True)
    try:
        for batch in range(3):
            server = launch()
            wire("discover", batch, 0)
            require(state() == {"ok": True, "state": "pending", "session": None},
                    "unexpected implicit Desktop authorization")
            require(not endpoint.exists() and source.is_dir() and not source.is_symlink(),
                    "unexpected Desktop IPC directory")
            endpoint.mkdir(mode=0o700)
            run("mount", "--bind", str(source), str(endpoint))
            try:
                require(endpoint.samefile(source), "private IPC mount mismatch")
                epoch = str(batch + 1)
                case = "inbox::tests::private_receive::latency::"
                case += "native::native_latency" if native else "resident_latency"
                command = [str(desktop), "--exact", case, "--ignored", "--nocapture"]
                window_env = env.copy()
                if separate:
                    window_env["LANLINK_FIRST_STREAM"] = "1"
                elif interval is not None:
                    window_env["LANLINK_E3_IDLE"] = "1"
                if native:
                    home = Path(f"/tmp/native-{epoch}")
                    home.mkdir(mode=0o700)
                    for key in ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY",
                                "DBUS_SESSION_BUS_ADDRESS", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"):
                        window_env.pop(key, None)
                    window_env.update(HOME=str(home), XDG_RUNTIME_DIR=str(home),
                                      LIBGL_ALWAYS_SOFTWARE="1", XDG_SESSION_TYPE="x11")
                    command = ["xvfb-run", "-a", "-s",
                               "-screen 0 1280x1100x24 -nolisten tcp", *command]
                child = subprocess.Popen(
                    command,
                    env={**window_env, "LANLINK_E3C_SCENARIO": "desktop-client",
                         "LANLINK_C1B2_SCOPE": str(scope), "LANLINK_E1_EPOCH": epoch,
                         "LANLINK_E1_MS": cadence},
                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1,
                )
                processes.append(child)
                prefix = candidate_active_prefix(child, timeout=12 if native else 5, marker=b"E1_ACTIVE\n")
                require(state() == {"ok": True, "state": "active", "session": epoch},
                        "Desktop latency subscription inactive")
                require(command_line(denied, "candidate-stimulus") == "SENT"
                        and command_line(denied, "quiet") == "QUIET", "excluded traffic")

                def one(direction, index):
                    direction = direction.upper()
                    require(command_line(child, f"{direction} {index}") == "E1_ARMED",
                            "missing Desktop arm")
                    if not separate and interval is not None and index and direction == "IN":
                        waits.append(desktop_poll.delay(batch, index))
                    before = time.monotonic_ns()
                    wire(direction.lower(), batch, index)
                    line = command_line(child, timeout=6)
                    row = sample(line, direction, batch, index, time.monotonic_ns() - before)
                    if index:
                        rows = received if direction == "IN" else sent
                        rows.append(row)
                    elif separate:
                        cold[direction.lower()].append(row[2] if direction == "IN" else row[3])
                    elif interval is not None and direction == "IN":
                        first.append(row)

                if separate:
                    periods.append(directional.stream(repeat, batch, one))
                else:
                    if interval is not None:
                        windows.append(desktop_poll.idle_pair(server, child, desktop, prefix))
                    if tracking:
                        baseline = desktop_poll.snapshot(server.pid, server.pid)
                    for index in range(11):
                        pair_start = time.monotonic_ns()
                        one("in", index)
                        one("out", index)
                        elapsed = (time.monotonic_ns() - pair_start) / 1_000_000_000
                        time.sleep(max(0, 0.60 - elapsed))
                if tracking:
                    end = desktop_poll.snapshot(server.pid, server.pid)
                    active.append([b - a for a, b in zip(baseline, end)])
                    time.sleep(1)
                    recovered.append(desktop_poll.idle_pair(server, child, desktop, prefix))
                    require(state() == {"ok": True, "state": "active", "session": epoch},
                            "Desktop subscription lost after activity")
                require(command_line(child, "REVOKE") == "E1_ARMED", "missing revoke arm")
                require(command_line(allowed, "candidate-revoke") == "SENT", "missing revoke")
                output, _ = child.communicate(timeout=8)
                cleared = output.count(f"[PASS] {label} resident conversation cleared after revoke")
                passed = "1 passed; 0 failed; 0 ignored" in prefix + output
                if native:
                    if tracking:
                        updates.append(desktop_poll.update_counts(output))
                    expected = 22 if cadence == "append" else 0
                    requests = [line for line in output.splitlines() if line.startswith("E2_REQUESTS")]
                    require(requests == [f"E2_REQUESTS {expected}"], "repaint count mismatch")
                    wake_count = 11 if worker else 0
                    if cadence == "receive-ack":
                        wake_count = 22
                    wakes = [line for line in output.splitlines() if line.startswith("E2_WAKES")]
                    require(wakes == [f"E2_WAKES {wake_count}"], "worker wake count mismatch")
                    require(output.count("E1_RESET") == 1 and output.count("E1_RETURN") == 1,
                            "missing unique reset or return")
                    print(f"[{stage}] extra_requests={expected} wakes={wake_count}", flush=True)
                    for diagnostic in output.splitlines():
                        if diagnostic.startswith(("E1_PANIC ", "E1_DISCONNECT", "E1_INVALIDATED")):
                            print(diagnostic, flush=True)
                    print(f"[E1b] exit={child.returncode} cleared={cleared} passed={passed} "
                          f"reset={output.count('E1_RESET')} returned={output.count('E1_RETURN')}",
                          flush=True)
                require(child.returncode == 0, f"Desktop latency exit {child.returncode}")
                require(cleared == 1, "missing unique Desktop clearing marker")
                require(passed, "missing Desktop libtest success")
                require(state()["state"] == "closed", "Desktop text session not closed")
                print(f"[PASS] {stage} epoch={epoch} first_packet={1 + batch * 4096}",
                      flush=True)
            finally:
                run("umount", str(endpoint))
                endpoint.rmdir()
            run_checked([*client, "stop", "--json"])
            stopped(server)
            require(command_line(allowed, "quiet") == "QUIET", "post-revoke traffic")
        logs = b"".join(p.read_bytes() for directory in
                        (root / "tmp/server-logs", Path("/tmp/server-logs"))
                        for p in directory.glob("*.log"))
        require(b"text_revoked" in logs and b"command_completed" in logs
                and b"probe-in-" not in logs and "测量-".encode() not in logs
                and b"192.0.2." not in logs and b"616c6c6f776564" not in logs, "log privacy")
        result.update(report(received, sent, None if native else int(cadence)))
        if separate:
            result.update(directional.report(repeat, periods, cold))
            result.update(policy=policy)
        elif interval is not None:
            result.update(desktop_poll.evidence(windows, waits, first, received))
            if policy == "activity":
                result.update(policy=policy)
            else:
                result.update(daemon_ms=policy)
            if tracking:
                result.update(desktop_poll.recovery(windows, active, recovered, updates,
                                                    os.sysconf("SC_CLK_TCK")))
        if native:
            order = dict(reply_first=sum(row[7] < row[8] for row in sent),
                         ack_first=sum(row[7] > row[8] for row in sent),
                         equal=sum(row[7] == row[8] for row in sent))
            require(sum(order.values()) == 30, "incomplete worker chronology")
            result.update(mode=cadence, extra_requests_per_batch=expected,
                          wakes_per_batch=wake_count, worker_order=order)
        result.update(exit=0)
    finally:
        result.update(inbound_completed=len(received), outbound_completed=len(sent),
                      end_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                      elapsed_seconds=round(time.monotonic() - started, 3))
        print("[END]", stage, json.dumps(result, sort_keys=True), flush=True)


def verify_foreground(daemon, cli, env, processes, allowed, denied, latency=None, desktop=None):
    # The production journal uses getpwuid_r and checks every ancestor.
    # Use a fresh account filesystem inside the already private tmpfs.
    root = Path("/tmp/foreground-root")
    root.mkdir(mode=0o755)
    for name in ("etc", "home", "tmp"):
        (root / name).mkdir(mode=0o700)
    (root / "tmp").chmod(0o1777)
    (root / "etc/passwd").write_text("fixture:x:0:0::/home:/bin/false\n")
    (root / "etc/nsswitch.conf").write_text("passwd: files\n")
    for binary in (daemon, cli):
        shutil.copy(binary, root / binary.name)
        for line in run("ldd", str(binary)).splitlines():
            for word in line.split():
                if word.startswith("/"):
                    library = Path(word)
                    require(".." not in library.parts and library.parts[1] in ("lib", "lib64", "usr"),
                            "unexpected dependency location")
                    dest = root / library.relative_to("/")
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy(library, dest)
    prefix = ["chroot", str(root)]
    server = [*prefix, "/lanlink-daemon"]
    client = [*prefix, "/lanlink"]
    env = {**env, "LANLINK_LOG_DIR": "/tmp/server-logs", "LANLINK_LOG_LEVEL": "INFO"}
    scope = json.loads(ip("-j", "link", "show", "dev", "chosen"))[0]["ifindex"]
    args = ["--foreground", "--text", str(scope), "192.0.2.1/24", "fixture", "host",
            "--ack-plaintext", "--confirm-isolated-network", "--confirm-no-legacy-identity",
            "--peer", "192.0.2.2:2425", "allowed", "host"]

    def run_checked(command, code=0):
        result = subprocess.run(command, env=env, stdin=subprocess.DEVNULL,
                                capture_output=True, timeout=6)
        require(result.returncode == code and (not code or not result.stdout),
                f"D unexpected process exit={result.returncode}")
        return result.stdout

    def launch():
        child = subprocess.Popen([*server, *args], env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        processes.append(child)
        require(command_line(child) == "READY", "D missing READY")
        return child

    def stopped(child):
        require(child.wait(timeout=5) == 0 and not child.stderr.read(), "D stop failed")
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as released:
            released.bind(("", PORT))
        run_checked([*server, "--check-packet-state"])
        require(command_line(denied, "quiet") == "QUIET", "D excluded link leaked")

    run_checked([*server, *args], 1)
    require(not (root / "home/.lanlink-packet-state-v1").exists(), "D implicitly provisioned")
    require(command_line(allowed, "quiet") == "QUIET", "D transmitted before provisioning")
    initialize = [*server, "--initialize-packet-state", "--confirm-new-namespace"]
    run_checked(initialize)
    run_checked(initialize, 1)
    if latency == ("--recovery-cli",):
        import recovery
        recovery.exercise(client, scope, env, processes, allowed, denied, root, launch, stopped,
                          run_checked, command_line)
        return
    if latency and latency[0] == "--snapshot-pair":
        import fairness
        fairness.exercise(client, scope, env, processes, allowed, denied, root, launch, stopped,
                          run_checked, command_line, latency[1], True, desktop)
        return
    if desktop is not None:
        measure_desktop(client, desktop, scope, env, processes, allowed, denied, root,
                        launch, stopped, run_checked)
        return
    if latency and latency[0] in ("--fair-cli", "--contest-cli"):
        import fairness
        fairness.exercise(client, scope, env, processes, allowed, denied, root, launch, stopped,
                          run_checked, command_line, latency[1], latency[0] == "--contest-cli")
        return
    if latency:
        poll_ms = None
        if latency[0] == "--poll-cli":
            poll_ms = "activity" if latency[1] == "activity" else int(latency[1])
        measure_text(client, scope, env, processes, allowed, denied, root, launch, stopped, run_checked,
                     timed=latency[0] == "--timed-cli", poll_ms=poll_ms,
                     resource_run=latency[0] == "--resource-cli")
        return
    first = launch()
    require(command_line(allowed, "candidate-discover") == "CANDIDATE-DISCOVERED",
            "D initial discovery failed")
    run_checked([*server, "--reserve-packet-state"], 1)
    verify_cli_text(client, env, processes, allowed, denied, root)
    stopped(first)
    require(command_line(allowed, "quiet") == "QUIET", "D post-revoke traffic")
    second = launch()
    require(command_line(allowed, "candidate-recovered-discover") == "CANDIDATE-DISCOVERED",
            "D journal did not resume at 4097")
    require(json.loads(run_checked([*client, "textstatus", "--json"]))["state"] == "pending",
            "D restarted session activated without a consumer")
    receiver = subprocess.Popen([*client, "receivetext", "--timeout", "5", "--json"],
                                env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE)
    processes.append(receiver)
    deadline = time.monotonic() + 4
    while json.loads(run_checked([*client, "textstatus", "--json"]))["state"] != "active":
        require(time.monotonic() < deadline and receiver.poll() is None, "D activation timeout")
        time.sleep(0.02)
    require(command_line(allowed, "candidate-recovered-text") == "CANDIDATE-ACK-PASS",
            "D missing recovered ACK")
    require(receiver.wait(timeout=5) == 0 and not receiver.stderr.read()
            and json.loads(receiver.stdout.read())["data"]["body"] == "peer-fixture",
            "D single receive failed")
    deadline = time.monotonic() + 4
    while json.loads(run_checked([*client, "textstatus", "--json"]))["state"] != "closed":
        require(time.monotonic() < deadline, "D last subscriber did not revoke")
        time.sleep(0.02)
    run_checked([*client, "stop", "--json"])
    stopped(second)
    require(command_line(allowed, "quiet") == "QUIET", "D post-close traffic")
    logs = b"".join(path.read_bytes() for path in (root / "tmp/server-logs").glob("*.log"))
    require(b"text_revoked" in logs and b"peer-fixture" not in logs
            and "辅助入口".encode() not in logs and b"192.0.2." not in logs,
            "D log privacy or lifecycle failure")
    print("[PASS] P03.04D Release pair, missing state refusal, exclusive journal, "
          "revoke, restart 4097, single receive ACK 4099, last consumer and UDP release",
          flush=True)


def verify_cli_text(cli, env, processes, allowed, denied, root=Path("/")):
    logs = root / "tmp/cli-text-logs"
    logs.mkdir(mode=0o700)
    env = {**env, "LANLINK_LOG_DIR": "/tmp/cli-text-logs", "LANLINK_LOG_LEVEL": "INFO"}

    def invoke(args, code=0, body=b""):
        child = subprocess.run([*cli, *args], input=body, capture_output=True, env=env, timeout=6)
        require(child.returncode == code, f"C2c {args[0]} exit={child.returncode}")
        if code:
            require(not child.stdout, "C2c unexpected failure output")
            return json.loads(child.stderr)
        require(not child.stderr, "C2c unexpected diagnostic")
        return json.loads(child.stdout)

    def state():
        return invoke(["textstatus", "--json"])

    require(state() == {"ok": True, "state": "pending", "session": None},
            "C2c pending status mismatch")
    scope = json.loads(ip("-j", "link", "show", "dev", "chosen"))[0]["ifindex"]
    target = f"{scope}/192.0.2.2:2425/616c6c6f776564/686f7374"
    send = ["sendtext", "--subscribe", "--stdin", "--json", "--to", target]
    content = "辅助入口\n多行".encode("utf-8")
    require(invoke(send, 4, content)["error"] == "ACCESS_DENIED"
            and state()["state"] == "pending", "C2c send activated pending session")

    def launch(args):
        child = subprocess.Popen([*cli, *args], env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        processes.append(child)
        return child

    listener = launch(["listentext", "--jsonl"])
    deadline = time.monotonic() + 4
    while True:
        status = state()
        if status["state"] == "active":
            break
        require(time.monotonic() < deadline and listener.poll() is None,
                "C2c listener activation timeout")
        time.sleep(0.02)
    require(status["session"] == "1", "C2c session mismatch")
    require(command_line(denied, "entry") == "SENT"
            and command_line(denied, "candidate-stimulus") == "SENT"
            and command_line(denied, "quiet") == "QUIET", "C2c excluded link leaked")
    require(command_line(allowed, "candidate-text") == "CANDIDATE-ACK-PASS",
            "C2c missing inbound ACK")
    ready, _, _ = select.select([listener.stdout], [], [], 4)
    require(ready, "C2c no received message")
    event = json.loads(listener.stdout.readline())
    require(event["type"] == "text.received" and event["data"]["session"] == "1"
            and event["data"]["body"] == "peer-fixture" and event["data"]["packet_number"] == 201,
            "C2c incoming event mismatch")
    require(invoke(["/receivetext", "/timeout:1", "--json"], 5)["error"] == "TIMEOUT",
            "C2c replay or timeout mismatch")
    require(invoke([*send[:-1], target + "00"], 4, content)["error"] == "ACCESS_DENIED",
            "C2c wrong identity accepted")
    sender = launch(send)
    sender.stdin.write(content)
    sender.stdin.close()
    require(command_line(allowed, "cli-outbound") == "CLI-WIRE-PASS",
            "C2c outbound exchange failed")
    require(sender.wait(timeout=5) == 0 and not sender.stderr.read(), "C2c send failed")
    require(json.loads(sender.stdout.read()) == {
        "accepted": True, "session": "1", "sequence": "1", "status": "ack_matched",
    }, "C2c send result mismatch")
    require(command_line(allowed, "candidate-revoke") == "SENT", "C2c peer EXIT failed")
    require(listener.wait(timeout=5) == 12 and not listener.stdout.read()
            and json.loads(listener.stderr.read())["error"] == "DISCONNECTED",
            "C2c listener did not close cleanly")
    require(state()["state"] == "closed", "C2c expected terminal closure")
    require(invoke(["stop", "--json"])["state"] == "stopped", "C2c stop failed")
    data = b"".join(path.read_bytes() for path in logs.glob("*.log"))
    require(b"command_completed" in data and b"peer-fixture" not in data
            and "辅助入口".encode() not in data and b"616c6c6f776564" not in data,
            "C2c text log privacy failure")
    print("[PASS] C2c CLI pending, explicit stream, ACK 3, timeout, exact target, "
          "UTF-8 4, matched ACK, disconnect and private logs", flush=True)


def verify_shared(cli, env, processes, allowed, denied, server, launch, check, crash):
    logs = Path("/tmp/shared-cli-logs")
    logs.mkdir(mode=0o700)
    env = dict(env, LANLINK_LOG_DIR=str(logs), LANLINK_LOG_LEVEL="INFO")

    def run_cli(*args):
        child = subprocess.Popen([cli, *args], env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        processes.append(child)
        return child

    def state():
        proc = subprocess.run([cli, "textstatus", "--json"], env=env, capture_output=True,
                              stdin=subprocess.DEVNULL, timeout=4)
        require(proc.returncode == 0 and not proc.stderr, "shared status failed")
        return json.loads(proc.stdout)

    require(state() == {"ok": True, "state": "pending", "session": None}, "expected pending")
    receiver = run_cli("receivetext", "--timeout", "8", "--json")
    deadline = time.monotonic() + 4
    while state() != {"ok": True, "state": "active", "session": "1"}:
        require(receiver.poll() is None and time.monotonic() < deadline, "shared activation failed")
        time.sleep(0.02)
    client = launch("desktop-client")
    prefix = candidate_active_prefix(client, marker=b"C1B2_ACTIVE\n")
    require(command_line(denied, "entry") == "SENT"
            and command_line(denied, "candidate-stimulus") == "SENT"
            and command_line(denied, "quiet") == "QUIET", "shared excluded link leaked")
    require(command_line(allowed, "candidate-text") == "CANDIDATE-ACK-PASS",
            "shared inbound ACK missing")
    prefix += candidate_active_prefix(client, marker=b"C1B2_RENDERED\n")
    require(receiver.wait(timeout=4) == 0 and not receiver.stderr.read(), "shared receive failed")
    event = json.loads(receiver.stdout.read())
    require(event["type"] == "text.received" and event["data"]["session"] == "1"
            and event["data"]["packet_number"] == 201 and event["data"]["body"] == "peer-fixture",
            "shared receive mismatch")
    require(state()["state"] == "active", "one-shot exit revoked the Desktop stream")
    client.stdin.write("SEND\n")
    client.stdin.flush()
    prefix += candidate_active_prefix(client, marker=b"SHARED_ACCEPTED\n")
    target = env["LANLINK_C1B2_SCOPE"] + "/192.0.2.2:2425/616c6c6f776564/686f7374"
    sender = run_cli("sendtext", "--subscribe", "--stdin", "--json", "--to", target)
    sender.stdin.write(b"shared-cli")
    sender.stdin.close()
    require(command_line(allowed, "shared-submit") == "PAIR", "missing shared datagrams")
    expected = {"accepted": True, "session": "1", "sequence": "2"}
    if crash:
        # Wait for both original datagrams to be retried without either ACK.
        require(command_line(allowed, "shared-retries") == "PAIR", "missing original retries")
        require(server.poll() is None and sender.poll() is None and client.poll() is None,
                "unexpected exit before forced termination")
        server.kill()
        require(server.wait(timeout=4) == -signal.SIGKILL, "shared server not killed")
        require(sender.wait(timeout=4) == 12
                and json.loads(sender.stderr.read()) == {"ok": False, "error": "DISCONNECTED"}
                and json.loads(sender.stdout.read()) == dict(expected, status="outcome_unknown"),
                "lost accepted CLI result misreported")
        check(client, "[PASS] shared crash cleared unconfirmed send", prefix)
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as released:
            released.bind(("", PORT))
        print("[PASS] P03.05A3 both retries, owned SIGKILL, unknown CLI result, "
              "Desktop cleared, UDP released", flush=True)
    else:
        require(command_line(allowed, "shared-cli-ack") == "ACK-5", "CLI ACK failed")
        require(sender.wait(timeout=4) == 0 and not sender.stderr.read()
                and json.loads(sender.stdout.read()) == dict(expected, status="ack_matched"),
                "shared CLI result mismatch")
        require(command_line(allowed, "shared-barrier") == "BARRIER", "missing barrier")
        prefix += candidate_active_prefix(client, marker=b"SHARED_STILL_WAITING\n")
        require(command_line(allowed, "shared-desktop-ack") == "ACK-4", "Desktop ACK failed")
        prefix += candidate_active_prefix(client, marker=b"SHARED_MATCHED\n")
        require(command_line(allowed, "candidate-revoke") == "SENT", "shared revoke failed")
        check(client, "[PASS] C1b2 explicit click, peer rendering and stream cleanup", prefix)
        check(server, "[PASS] B2c2 desktop stopped, port released and journal resumed at 4097")
        print("[PASS] P03.05A2 shared receive 201, CLI exit, Desktop 4 and CLI 5, "
              "reverse ACKs, barrier 203, revoke and journal recovery", flush=True)
    require(command_line(allowed, "quiet") == "QUIET"
            and command_line(denied, "quiet") == "QUIET", "traffic after shared shutdown")
    data = b"".join(path.read_bytes() for path in logs.glob("*.log"))
    require(b"command_completed" in data and b"peer-fixture" not in data
            and b"shared-cli" not in data and b"616c6c6f776564" not in data
            and b"192.0.2." not in data, "shared CLI logs missing or unredacted")


def verify_bound_ipc(binary, env, processes, allowed, denied, scenario, desktop=None, cli=None,
                     shared=None):
    def launch(role):
        executable = binary
        test = "packet_state::tests::native_candidate_process_in_private_namespace"
        if role == "desktop-client":
            executable = desktop
            case = shared or "receive_and_revoke"
            test = "inbox::tests::private_receive::" + case
        child = subprocess.Popen(
            [str(executable), "--exact", test, "--ignored", "--nocapture"],
            env={**env, "LANLINK_E3C_SCENARIO": role},
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
        )
        processes.append(child)
        return child

    def check(child, marker, prefix=""):
        stdout, _ = child.communicate(timeout=8)
        stdout = prefix + stdout
        print(stdout, end="", flush=True)
        require(child.returncode == 0 and "1 passed; 0 failed; 0 ignored" in stdout
                and marker in stdout, "B2c2 process failed: " + marker)

    server = launch(scenario)
    require(command_line(allowed, "candidate-discover", timeout=8)
            == "CANDIDATE-DISCOVERED", "B2c2 private discovery failed")
    if shared:
        verify_shared(cli, env, processes, allowed, denied, server, launch, check,
                      shared == "shared_crash")
        return
    if scenario == "cli":
        verify_cli_text([cli], env, processes, allowed, denied)
        check(server, "[PASS] B2c2 cli stopped, port released and journal resumed at 4097")
        require(command_line(allowed, "quiet") == "QUIET"
                and command_line(denied, "quiet") == "QUIET", "C2c leaked after revoke")
        return
    client = launch("ipc-client" if scenario == "ipc-kill" else scenario + "-client")
    active = b"C1B2_ACTIVE\n" if scenario == "desktop" else b"B2C2_ACTIVE\n"
    prefix = candidate_active_prefix(client, marker=active)
    require(command_line(denied, "entry") == "SENT", "excluded entry failed")
    require(command_line(denied, "candidate-stimulus") == "SENT", "excluded text failed")
    require(command_line(denied, "quiet") == "QUIET", "B2c2 excluded link leaked")
    if scenario in ("ipc", "desktop"):
        require(command_line(allowed, "candidate-text") == "CANDIDATE-ACK-PASS",
                "B2c2 inbound ACK mismatch")
    if scenario == "ipc":
        require(command_line(allowed, "ipc-outbound", timeout=7) == "IPC-WIRE-PASS",
                "B2c2 outbound exchange failed")
    elif scenario in ("ipc-revoke", "desktop"):
        if scenario == "desktop":
            prefix += candidate_active_prefix(client, marker=b"C1B2_RENDERED\n")
            require(command_line(allowed, "desktop-outbound", timeout=5) == "DESKTOP-WIRE-PASS",
                    "C1c Desktop outbound exchange failed")
            prefix += candidate_active_prefix(client, marker=b"C1C_ACK_MATCHED\n")
            print("[PASS] C1c Desktop UTF-8 SENDMSG 4 and matched ACK rendered", flush=True)
            require(command_line(allowed, "desktop-keyboard", timeout=5) == "KEYBOARD-WIRE-PASS",
                    "C1d Desktop keyboard exchange failed")
            prefix += candidate_active_prefix(client, marker=b"[PASS] C1d IME confirmation, "
                                                            b"multiline Enter send and matched ACK\n")
            print("[PASS] C1d Desktop keyboard SENDMSG 5 with exact multiline bytes", flush=True)
            if "D06B_BOTH_ACCEPTED\n" not in prefix:
                prefix += candidate_active_prefix(client, marker=b"D06B_BOTH_ACCEPTED\n")
            require(command_line(allowed, "desktop-pair") == "ACK-7", "06B send pair failed")
            prefix += candidate_active_prefix(client, marker=b"D06B_SECOND_ONLY\n")
            require(command_line(allowed, "desktop-first-ack") == "ACK-6", "06B first ACK failed")
            prefix += candidate_active_prefix(client, marker=b"[PASS] 06B both sends accepted, "
                                                            b"reverse ACKs matched independently\n")
            require(command_line(allowed, "desktop-retry") == "ACK-8", "06C retry failed")
            prefix += candidate_active_prefix(client, marker=b"[PASS] 06C synthetic unknown row, "
                                                            b"explicit retry via IPC and independent ACK\n")
        require(command_line(allowed, "candidate-revoke") == "SENT", "peer EXIT failed")
    else:
        require(scenario == "ipc-kill" and client.poll() is None,
                "B2c3 missing active client")
        # Kill only our typed IPC client. Keep the same server running through
        # both independent checks and the intervening peer stimuli.
        client.kill()
        stdout, _ = client.communicate(timeout=5)
        require(client.returncode == -signal.SIGKILL and "test result:" not in prefix + stdout,
                "B2c3 client did not terminate via SIGKILL")
        marker = "[PASS] B2c3 closed, UDP released and old epoch denied, finish="
        check(launch("ipc-check"), marker + "false")
        require(command_line(allowed, "entry") == "SENT", "B2c3 reentry failed")
        require(command_line(allowed, "candidate-stimulus") == "SENT", "B2c3 text failed")
        require(command_line(allowed, "quiet") == "QUIET", "B2c3 responded after client loss")
        require(command_line(denied, "quiet") == "QUIET", "B2c3 excluded link leaked")
        require(server.poll() is None, "B2c3 server exited before IPC stop")
        check(launch("ipc-finish"), marker + "true")
    if scenario == "desktop":
        check(client, "[PASS] C1b2 explicit click, peer rendering and stream cleanup", prefix)
    elif scenario != "ipc-kill":
        check(client, "[PASS] B2c2 typed IPC client verified", prefix)
    check(server, f"[PASS] B2c2 {scenario} stopped, port released and journal resumed at 4097")
    require(command_line(allowed, "quiet") == "QUIET", "B2c2 unexpected traffic after stop")
    require(command_line(denied, "quiet") == "QUIET", "B2c2 excluded EXIT leaked")
    if scenario == "desktop":
        print("[PASS] C1b2 UDP ACK, Desktop receive, peer EXIT and excluded link quiet", flush=True)
    elif scenario == "ipc":
        print("[PASS] B2c2 native IPC, wire 1-5, matched ACK and excluded link quiet", flush=True)
    elif scenario == "ipc-revoke":
        print("[PASS] B2c2 peer EXIT, stream closed, replay denied and IPC stop", flush=True)
    else:
        print("[PASS] B2c3 last client SIGKILL, no reactivation and local stop", flush=True)


def verify_desktop_discovery(daemon, desktop, env, processes, allowed, denied):
    # Both binaries run from a sibling pair inside the fresh, private tmpfs.
    folder = Path("/tmp/discovery-pair")
    folder.mkdir(mode=0o700)
    client = shutil.copy(desktop, folder / "desktop-test")
    shutil.copy(daemon, folder / "lanlink-daemon")
    index = json.loads(ip("-j", "link", "show", "dev", "chosen"))[0]["ifindex"]
    case = "preferences::network::tests::private_discovery::launch_and_revoke"
    child = subprocess.Popen(
        [client, "--exact", case, "--ignored", "--nocapture"],
        env={**env, "LANLINK_E3C_SCENARIO": "desktop-client", "LANLINK_C1B2_SCOPE": str(index),
             "LANLINK_LOG_DIR": "/tmp/discovery-logs", "LANLINK_LOG_LEVEL": "INFO"},
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    )
    processes.append(child)

    def marker(label):
        output = candidate_active_prefix(child, timeout=18, marker=(label + "\n").encode())
        print(output, end="", flush=True)

    def proceed():
        child.stdin.write("continue\n")
        child.stdin.flush()

    def quiet(peer):
        require(command_line(peer, "quiet") == "QUIET", "unexpected discovery traffic")

    def released():
        require(not Path("/tmp/lanlink-0/v1.sock").exists(), "IPC endpoint not released")
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
            probe.bind(("", PORT))

    marker("REVIEWED")
    quiet(allowed)
    quiet(denied)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as occupied:
        occupied.bind(("", PORT))
        proceed()
        marker("CONFLICT")
    released()
    quiet(allowed)
    quiet(denied)
    print("[PASS] 04B5c consent required, UDP conflict rejected, IPC released", flush=True)
    proceed()
    marker("FIRST_READY")
    require(command_line(allowed, "announce") == "RECEIVED", "selected ENTRY missing")
    require(command_line(denied, "entry") == "SENT", "excluded stimulus failed")
    require(command_line(allowed, "entry") == "SENT", "selected stimulus failed")
    require(command_line(allowed, "answer") == "RECEIVED", "selected ANSENTRY missing")
    quiet(denied)
    proceed()
    marker("STOPPED")
    require(command_line(allowed, "exit") == "RECEIVED", "selected EXIT missing")
    quiet(denied)
    released()
    print("[PASS] 04B5c egui launch, Release ENTRY/ANSENTRY, one peer, text off, owned stop",
          flush=True)
    proceed()
    marker("SECOND_READY")
    require(command_line(allowed, "announce") == "RECEIVED", "second ENTRY missing")
    ip("link", "set", "chosen", "down")
    proceed()
    require(child.wait(timeout=18) == 0, "Desktop did not observe revocation and exit")
    result = child.stdout.read()
    print(result, end="", flush=True)
    require("test result: ok. 1 passed" in result, "missing isolated Desktop success")
    quiet(denied)
    released()
    logs = list(Path("/tmp/discovery-logs").glob("lanlink-daemon-*.log"))
    require(logs, "Daemon diagnostics missing")
    data = b"".join(path.read_bytes() for path in logs)
    require(b"event=discovery_revoked " in data, "missing revocation diagnostic")
    require(all(value not in data for value in (b"fixture", b"192.0.2.", b"198.51.100.")),
            "discovery aliases or addresses in logs")
    print("[PASS] 04B5c fresh launch, revocation, IPC disabled, excluded link quiet, UDP released",
          flush=True)


def verify_candidate(binary, host_ns, host_mount, desktop=None, cli=None, foreground=False,
                     shared=None, latency=None):
    require(namespace() != host_ns, "host networking refused")
    require(os.readlink("/proc/self/ns/mnt") != host_mount, "host mounts refused")
    require(os.geteuid() == 0, "mapped root required")
    empty_namespace()
    paths = [path for path in (SCRIPT, binary, desktop, cli) if path is not None]
    require(not any(str(path).startswith("/tmp/") for path in paths),
            "fixture binaries must be outside private tmpfs")
    require(not any("shared:" in line.split(" - ", 1)[0]
                    for line in Path("/proc/self/mountinfo").read_text().splitlines()),
            "shared mount propagation refused")
    before = os.stat("/tmp")
    run("mount", "-t", "tmpfs", "-o", "mode=1777,nosuid,nodev", "tmpfs", "/tmp")
    after = os.stat("/tmp")
    require((before.st_dev, before.st_ino) != (after.st_dev, after.st_ino)
            and after.st_uid == 0 and after.st_mode & 0o7777 == 0o1777
            and not Path("/tmp/lanlink-0").exists(), "IPC namespace not fresh")
    env = {key: value for key, value in os.environ.items() if not key.startswith("LANLINK_")}
    env.update({
        "TMPDIR": "/tmp",
        "LANLINK_E3C_NETNS": namespace(),
        "LANLINK_E3C_HOST_NETNS": host_ns,
        "LANLINK_E3C_MNTNS": os.readlink("/proc/self/ns/mnt"),
        "LANLINK_E3C_HOST_MNTNS": host_mount,
    })
    processes = []
    try:
        ip("link", "set", "lo", "up")
        allowed = add_peer(processes, "chosen", "192.0.2", "allowed", host_ns)
        denied = add_peer(processes, "excluded", "198.51.100", "excluded", host_ns)
        require(not json.loads(ip("-j", "-4", "route", "show", "default")),
                "default route refused")
        if desktop is not None and foreground and not latency:
            verify_desktop_discovery(binary, desktop, env, processes, allowed, denied)
            return
        if foreground:
            verify_foreground(binary, cli, env, processes, allowed, denied, latency, desktop)
            return
        if cli is not None and not shared:
            verify_bound_ipc(binary, env, processes, allowed, denied, "cli", cli=cli)
            return
        if desktop is not None:
            index = json.loads(ip("-j", "link", "show", "dev", "chosen"))[0]["ifindex"]
            env["LANLINK_C1B2_SCOPE"] = str(index)
            verify_bound_ipc(binary, env, processes, allowed, denied, "desktop", desktop, cli, shared)
            return
        journal = Path("/tmp/lanlink-packet-e3c-crash/numbers.v1")
        require(not journal.parent.exists(), "crash fixture must be fresh")
        checkpoint = None
        for scenario in ("normal", "revoke", "crash", "recover"):
            # All are separate candidate processes. Only crash/recover share
            # an explicitly provisioned journal and Instance in private tmpfs.
            command = "candidate-recovered" if scenario == "recover" else "candidate"
            child = subprocess.Popen(
                [str(binary), "--exact",
                 "packet_state::tests::native_candidate_process_in_private_namespace",
                 "--ignored", "--nocapture"],
                env={**env, "LANLINK_E3C_SCENARIO": scenario},
                stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=subprocess.PIPE, text=True,
            )
            processes.append(child)
            require(command_line(allowed, command + "-discover", timeout=8)
                    == "CANDIDATE-DISCOVERED", "candidate discovery failed")
            prefix = candidate_active_prefix(child)
            require(command_line(allowed, command + "-text", timeout=5)
                    == "CANDIDATE-ACK-PASS", "candidate text exchange failed")
            require(command_line(denied, "entry") == "SENT", "excluded ENTRY stimulus failed")
            require(command_line(denied, "candidate-stimulus") == "SENT",
                    "excluded text stimulus failed")
            require(command_line(denied, "quiet") == "QUIET", "excluded candidate traffic leaked")
            require(child.poll() is None, "candidate exited before requested stop")
            if scenario == "crash":
                checkpoint = journal.stat()
                require(checkpoint.st_size > 0, "empty crash journal")
                child.kill()
                stdout, stderr = child.communicate(timeout=8)
                stdout = prefix + stdout
                print(stdout, end="", flush=True)
                if stderr:
                    print(stderr, end="", file=sys.stderr, flush=True)
                require(child.returncode == -signal.SIGKILL
                        and "test result: ok." not in stdout,
                        "candidate did not terminate via SIGKILL")
                after = journal.stat()
                require((after.st_dev, after.st_ino, after.st_size)
                        == (checkpoint.st_dev, checkpoint.st_ino, checkpoint.st_size),
                        "crash journal changed at termination")
                require(command_line(allowed, "quiet") == "QUIET", "crash emitted EXIT")
                require(command_line(denied, "quiet") == "QUIET", "crash leaked traffic")
                print("[PASS] E3c2b2 active candidate killed, original journal retained",
                      flush=True)
                continue
            if scenario == "recover":
                after = journal.stat()
                require(checkpoint is not None
                        and (after.st_dev, after.st_ino) == (checkpoint.st_dev, checkpoint.st_ino)
                        and after.st_size > checkpoint.st_size,
                        "recovery did not append to original journal")
            if scenario in ("normal", "recover"):
                child.terminate()
                require(command_line(allowed, command + "-exit") == "CANDIDATE-EXIT-PASS",
                        "candidate EXIT not observed")
                marker = ("[PASS] E3c2b2 recovered candidate stopped and owners recovered"
                          if scenario == "recover" else
                          "[PASS] E3c2a candidate stopped and owners recovered")
            else:
                # Revocation is a real peer EXIT. No external STOP or signal
                # can satisfy this case; the candidate must return on its own.
                require(command_line(allowed, "candidate-revoke") == "SENT",
                        "candidate revocation stimulus failed")
                marker = "[PASS] E3c2b1 candidate revoked and owners recovered"
            stdout, stderr = child.communicate(timeout=8)
            stdout = prefix + stdout
            print(stdout, end="", flush=True)
            if stderr:
                print(stderr, end="", file=sys.stderr, flush=True)
            require(child.returncode == 0 and "1 passed; 0 failed; 0 ignored" in stdout
                    and marker in stdout, "exact candidate process did not pass")
            require(command_line(denied, "quiet") == "QUIET", "candidate EXIT leaked")
            if scenario == "normal":
                print("[PASS] E3c2a pending refusal, active ACK, EXIT and excluded link quiet",
                      flush=True)
            elif scenario == "revoke":
                require(command_line(allowed, "quiet") == "QUIET", "revocation emitted EXIT")
                require(command_line(allowed, "entry") == "SENT", "reentry stimulus failed")
                require(command_line(allowed, "candidate-stimulus") == "SENT",
                        "post-revocation text stimulus failed")
                require(command_line(allowed, "quiet") == "QUIET",
                        "candidate responded after terminal revocation")
                print("[PASS] E3c2b1 active peer EXIT, terminal revocation and no fallback",
                      flush=True)
            else:
                require(command_line(allowed, "quiet") == "QUIET", "recovered EXIT repeated")
                print("[PASS] E3c2b2 fresh authorization, native wire 4097-4100 and journal reuse",
                      flush=True)
        for scenario in ("ipc", "ipc-revoke", "ipc-kill"):
            verify_bound_ipc(binary, env, processes, allowed, denied, scenario)
    finally:
        for process in reversed(processes):
            cleanup(process)


def isolated_run(binary, daemon=False, session=False, faults=False, candidate=False, desktop=None, cli=None,
                 foreground=False, shared=None, latency=None):
    args = ["unshare", "--user", "--map-root-user", "--net"]
    if daemon or candidate:
        args += ["--mount", "--propagation", "private"]
    args += ["--", sys.executable, str(SCRIPT),
             ("--candidate-inside" if candidate else "--daemon-inside" if daemon else
              "--session-fault-inside" if faults else
              "--session-inside" if session else "--inside"),
             str(binary), namespace()]
    if daemon or candidate:
        args += [os.readlink("/proc/self/ns/mnt")]
    if shared:
        args += ["--shared-crash" if shared == "shared_crash" else "--shared-clients",
                 str(desktop), str(cli)]
    elif latency and latency[0] == "--snapshot-pair":
        args += [*latency, str(desktop), str(cli)]
    elif latency == ("--desktop-latency",):
        args += ["--desktop-latency", str(desktop), str(cli)]
    elif desktop is not None:
        args += ["--discovery-desktop" if foreground else "--desktop-test", str(desktop)]
    elif latency:
        args += [*latency, str(cli)]
    elif cli is not None:
        args += ["--foreground-cli" if foreground else "--cli-test", str(cli)]
    child = subprocess.Popen(args, start_new_session=True)
    try:
        return child.wait(timeout=90 if latency == ("--desktop-latency",) else
                          60 if daemon or candidate else 40)
    finally:
        # Kill only the private process group, including remaining peer helpers.
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        child.wait(timeout=5)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--peer", nargs=3)
    parser.add_argument("--inside", nargs=2)
    parser.add_argument("--daemon-inside", nargs=3)
    parser.add_argument("--candidate-inside", nargs=3)
    parser.add_argument("--candidate-test", type=Path)
    client = parser.add_mutually_exclusive_group()
    client.add_argument("--desktop-test", type=Path)
    client.add_argument("--desktop-latency", nargs=2, type=Path, metavar=("DESKTOP", "CLI"))
    client.add_argument("--discovery-desktop", type=Path)
    client.add_argument("--cli-test", type=Path)
    client.add_argument("--foreground-cli", type=Path)
    client.add_argument("--latency-cli", type=Path)
    client.add_argument("--timed-cli", type=Path)
    client.add_argument("--resource-cli", type=Path)
    client.add_argument("--recovery-cli", type=Path)
    client.add_argument("--snapshot-pair", nargs=3, metavar=("POLICY", "DESKTOP", "CLI"))
    client.add_argument("--contest-cli", nargs=2, metavar=("POLICY", "CLI"))
    client.add_argument("--fair-cli", nargs=2, metavar=("POLICY", "CLI"))
    client.add_argument("--poll-cli", nargs=2, metavar=("INTERVAL_MS", "CLI"))
    client.add_argument("--shared-clients", nargs=2, type=Path)
    client.add_argument("--shared-crash", nargs=2, type=Path)
    parser.add_argument("--session-inside", nargs=2)
    parser.add_argument("--session-test", type=Path)
    parser.add_argument("--session-fault-inside", nargs=2)
    parser.add_argument("--session-fault-test", type=Path)
    parser.add_argument("binary", nargs="?")
    parser.add_argument("--release-dir", type=Path)
    args = parser.parse_args()
    desktop = None
    cli = None
    latency = None
    if args.resource_cli:
        latency = ("--resource-cli",)
        cli = args.resource_cli.resolve(strict=True)
    elif args.recovery_cli:
        latency = ("--recovery-cli",)
        cli = args.recovery_cli.resolve(strict=True)
    elif args.snapshot_pair:
        policy, window, sender = args.snapshot_pair
        require(policy in ("stock50", "queue50", "short50", "pages50", "multi1", "multi2"), "unexpected snapshot policy")
        desktop, cli = Path(window).resolve(strict=True), Path(sender).resolve(strict=True)
        latency = ("--snapshot-pair", policy)
    elif args.desktop_latency:
        desktop, cli = (path.resolve(strict=True) for path in args.desktop_latency)
        latency = ("--desktop-latency",)
    elif args.latency_cli:
        latency = ("--latency-cli",)
    elif args.timed_cli:
        latency = ("--timed-cli",)
    elif args.fair_cli or args.contest_cli:
        policy, binary_path = args.fair_cli or args.contest_cli
        require(policy in ("50", "activity", "10", "pages50"), "unexpected fairness policy")
        latency = ("--fair-cli" if args.fair_cli else "--contest-cli", policy)
        cli = Path(binary_path).resolve(strict=True)
    elif args.poll_cli:
        interval, binary_path = args.poll_cli
        require(interval in ("50", "20", "10", "activity"), "unexpected comparison interval")
        latency = ("--poll-cli", interval)
        cli = Path(binary_path).resolve(strict=True)
    foreground = latency is not None or args.foreground_cli is not None or args.discovery_desktop is not None
    pair = args.shared_clients or args.shared_crash
    shared = None
    if args.desktop_test or args.cli_test or foreground or pair:
        require(bool(args.candidate_test) != bool(args.candidate_inside)
                and not any((args.peer, args.inside, args.daemon_inside, args.session_inside,
                             args.session_fault_inside, args.session_test, args.session_fault_test,
                             args.binary, args.release_dir)), "client requires a candidate pair")
        if pair:
            desktop, cli = (path.resolve(strict=True) for path in pair)
            shared = "shared_crash" if args.shared_crash else "shared_clients"
        elif args.desktop_test or args.discovery_desktop:
            desktop = (args.desktop_test or args.discovery_desktop).resolve(strict=True)
        elif cli is None:
            cli = (args.foreground_cli or args.latency_cli or args.timed_cli or args.cli_test).resolve(strict=True)
    if args.peer:
        peer(*args.peer)
    elif args.inside:
        verify(Path(args.inside[0]), args.inside[1])
    elif args.daemon_inside:
        verify_daemon(Path(args.daemon_inside[0]), *args.daemon_inside[1:])
    elif args.candidate_inside:
        verify_candidate(Path(args.candidate_inside[0]), *args.candidate_inside[1:], desktop=desktop, cli=cli,
                                foreground=foreground, shared=shared, latency=latency)
    elif args.session_inside:
        verify_session(Path(args.session_inside[0]), args.session_inside[1])
    elif args.session_fault_inside:
        verify_session(Path(args.session_fault_inside[0]), args.session_fault_inside[1], faults=True)
    elif args.candidate_test:
        require(args.binary is None and args.release_dir is None
                and args.session_test is None and args.session_fault_test is None,
                "candidate-only fixture required")
        binary = args.candidate_test.resolve(strict=True)
        started = time.monotonic()
        result = 1
        print("[START]", datetime.datetime.now(datetime.timezone.utc).isoformat(), flush=True)
        try:
            result = isolated_run(binary, candidate=True, desktop=desktop, cli=cli,
                                foreground=foreground, shared=shared, latency=latency)
        finally:
            print("[END]", datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  f"elapsed={time.monotonic() - started:.3f}s exit={result}", flush=True)
        sys.exit(result)
    elif args.session_test or args.session_fault_test:
        require(args.binary is None and args.release_dir is None, "session-only fixture required")
        require(not (args.session_test and args.session_fault_test), "select one session fixture")
        binary = (args.session_fault_test or args.session_test).resolve(strict=True)
        started = time.monotonic()
        result = 1
        print("[START]", datetime.datetime.now(datetime.timezone.utc).isoformat(), flush=True)
        try:
            result = isolated_run(binary, session=True, faults=args.session_fault_test is not None)
        finally:
            print("[END]", datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  f"elapsed={time.monotonic() - started:.3f}s exit={result}", flush=True)
        sys.exit(result)
    else:
        require(args.binary is not None, "compiled fixture path required")
        require(args.release_dir is not None, "explicit Release directory required")
        binary = Path(args.binary).resolve(strict=True)
        release = args.release_dir.resolve(strict=True)
        require(release.is_dir() and all((release / name).is_file()
                    for name in ("lanlink", "lanlink-daemon")), "Release pair required")
        started = time.monotonic()
        result = 1
        print("[START]", datetime.datetime.now(datetime.timezone.utc).isoformat(), flush=True)
        try:
            result = isolated_run(binary)
            if result == 0:
                print("[CHECK] explicit Release pair; no build-directory fallback", flush=True)
                result = isolated_run(release, daemon=True)
        finally:
            print("[END]", datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  f"elapsed={time.monotonic() - started:.3f}s exit={result}", flush=True)
        sys.exit(result)


if __name__ == "__main__":
    main()
