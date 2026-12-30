"""E4b: private Linux veth peer and two-client snapshot comparison."""
from concurrent.futures import ThreadPoolExecutor
import json
import select
import time

from fairness import accepted, body, check, identify
from snapshot_contention import measure

LAGS = (0, 350, 650, 350)


def peer(command, sock, address):
    if command == "e4b-fill":
        for i in range(255):
            sock.sendto(f"1:{5000+i}:pad{i:03}:host:3:".encode(), address)
            if i % 16 == 15:
                time.sleep(0.08)
        time.sleep(0.30)
        return "FILLED"
    action, index, number = command.split(":")
    index, number = int(index), int(number)
    check(action == "e4b-send" and 0 <= index < 4 and 4 <= number <= 7, "bad wire case")
    if not select.select([sock], [], [], 2)[0]:
        return "NONE"
    data, source = sock.recvfrom(8192)
    received = time.monotonic_ns()
    check(source == address and identify(data, number, index, {0}) == 0, "unexpected UDP")
    sock.sendto(f"1:{3000+number}:allowed:host:33:{number}\0".encode(), address)
    return f"{received} {time.monotonic_ns()}"


def snapshot(output, scope):
    result = json.loads(output)
    check(result["ok"] and result["discovery"] == "enabled" and result["total"] == 256
          and result["snapshot_id"] > 0, "incomplete CLI snapshot")
    names = ["allowed"] + [f"pad{i:03}" for i in range(255)]
    for row, name in zip(result["peers"], names, strict=True):
        check(row["interface_scope"] == scope and row["ipv4"] == "192.0.2.2"
              and row["port"] == 2425 and row["name_hex"] == name.encode().hex()
              and row["host_hex"] == b"host".hex(), "wrong CLI peer")
    return result["snapshot_id"]


def exercise_pages(desktop, scope, env, processes, root, spawn, wire, target, drafts):
    check(wire("e4b-fill") == "FILLED", "missing synthetic discovery")

    def rounds(child, previous, marker):
        def observe():
            result = marker(child)
            return result, time.monotonic_ns()

        rows = []
        sent = 0
        with ThreadPoolExecutor(max_workers=2) as pool:
            for kind in ("users", "send"):
                for index, lag in enumerate(LAGS):
                    start = time.monotonic_ns()
                    child.stdin.write(b"REFRESH\n")
                    gui = pool.submit(observe)
                    if lag:
                        time.sleep(lag / 1000)
                    launch = time.monotonic_ns()
                    sending = kind == "send"
                    if sending:
                        cli = spawn("sendtext", "--subscribe", "--stdin", "--json", "--to", target)
                        packet = pool.submit(wire, f"e4b-send:{index}:{4+sent}")
                        output, errors = cli.communicate(body(index, 0), timeout=6)
                    else:
                        cli = spawn("users", "--json")
                        output, errors = cli.communicate(timeout=6)
                    done = time.monotonic_ns()
                    gui_id, refresh = gui.result(timeout=7)
                    observed = packet.result(timeout=7) if sending else "NONE"
                    cli_id = 0
                    udp = ack = 0
                    ok = cli.returncode == 0
                    if not ok:
                        check(cli.returncode == 10 and not output and observed == "NONE"
                              and json.loads(errors) == {"ok": False, "error": "RESOURCE_LIMIT"},
                              "unexpected refusal or stray UDP")
                    elif sending:
                        check(not errors and observed != "NONE", "missing UDP")
                        udp, ack = map(int, observed.split())
                        check(launch <= udp <= ack <= done, "wire clock mismatch")
                        accepted(json.loads(output), sent + 1, 1)
                        sent += 1
                    else:
                        check(not errors, "CLI diagnostic")
                        cli_id = snapshot(output, scope)
                    check(gui_id or ok, "both clients rejected")
                    ids = sorted(v for v in (gui_id, cli_id) if v)
                    if not sending:
                        check(ids == list(range(previous + 1, previous + 1 + len(ids))),
                              "query sequence gap")
                    if ids:
                        check(ids[0] > previous, "stale snapshot")
                        previous = ids[-1]
                    rows.append([kind, lag, (launch-start)//1000, gui_id, int(ok),
                                 (refresh-start)//1000, (done-launch)//1000,
                                 (udp-launch)//1000 if udp else 0,
                                 (done-ack)//1000 if ack else 0])
        check(sent and any(row[4] for row in rows[:4]), "no positive control")
        if drafts:
            child.stdin.write(b"DRAFTS\n")
            recovered = marker(child)
            check(recovered >= previous + 4, "missing draft recovery sequence")
            cli = spawn("users", "--json")
            output, errors = cli.communicate(timeout=6)
            check(cli.returncode == 0 and not errors and snapshot(output, scope) == recovered + 1,
                  "CLI did not recover after draft contention")
            check(wire("quiet") == "QUIET", "unexpected draft traffic")
            print("[PASS] Desktop 06G busy=2 restored=2 enter=2 cli=1", flush=True)
        return dict(columns=["action", "lag_ms", "offset_us", "gui_id", "cli_ok",
                             "refresh_us", "cli_us", "to_udp_us", "after_ack_us"],
                    samples=rows, sent=sent)

    if drafts:
        env = dict(env, LANLINK_06G="drafts")
    return measure(desktop, scope, env, processes, root, spawn, rounds)
