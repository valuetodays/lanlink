"""Private E3c3 Desktop/CLI users contention. Zero denotes explicit busy only."""
import json
from pathlib import Path
import select
import subprocess
import time

from fairness import check


def snapshot_marker(child):
    deadline = time.monotonic() + 6
    while True:
        left = deadline - time.monotonic()
        check(left > 0 and select.select([child.stdout], [], [], left)[0], "Desktop timeout")
        line = child.stdout.readline()
        check(line, "Desktop ended before snapshot")
        if b"SNAP " in line:
            value = int(line.split(b"SNAP ")[1])
            check(value >= 0, "invalid Desktop result")
            return value


def cli_snapshot(child, scope):
    output, errors = child.communicate(timeout=6)
    if child.returncode == 10:
        check(not output and json.loads(errors) == {"ok": False, "error": "RESOURCE_LIMIT"},
              "unexpected CLI refusal")
        return 0
    check(child.returncode == 0 and not errors, "CLI query failed")
    value = json.loads(output)
    check(value["ok"] and value["discovery"] == "enabled" and value["total"] == 1
          and value["snapshot_id"] > 0, "incomplete CLI snapshot")
    peer, = value["peers"]
    expected = dict(interface_scope=scope, ipv4="192.0.2.2", port=2425,
                    name_hex=b"allowed".hex(), host_hex=b"host".hex())
    check(all(peer[k] == v for k, v in expected.items()), "wrong CLI peer")
    return value["snapshot_id"]


def measure(desktop, scope, env, processes, root, spawn, experiment=None):
    endpoint = Path("/tmp/lanlink-0")
    source = root / "tmp/lanlink-0"
    check(not endpoint.exists() and source.is_dir() and not source.is_symlink(), "IPC root")
    endpoint.mkdir(mode=0o700)
    subprocess.run(["mount", "--bind", source, endpoint], check=True, timeout=5)
    try:
        check(endpoint.samefile(source), "IPC mount mismatch")
        case = "inbox::tests::private_receive::latency::snapshot_contention"
        options = dict(env, LANLINK_E3C_SCENARIO="desktop-client", LANLINK_C1B2_SCOPE=str(scope))
        if experiment is not None:
            options["LANLINK_E4B"] = "pages"
        child = subprocess.Popen(
            [desktop, "--exact", case, "--ignored", "--nocapture"],
            env=options,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0)
        processes.append(child)
        previous = snapshot_marker(child)
        check(previous > 0, "initial snapshot missing")
        if experiment is not None:
            result = experiment(child, previous, snapshot_marker)
            child.stdin.close()
            check(child.wait(timeout=5) == 0, "multipage Desktop failed")
            return result
        pairs = []
        for index in range(8):
            time.sleep(0.30)
            if index % 2 == 0:
                cli = spawn("users", "--json")
            child.stdin.write(b"REFRESH\n")
            if index % 2 != 0:
                cli = spawn("users", "--json")
            gui_id = snapshot_marker(child)
            cli_id = cli_snapshot(cli, scope)
            ids = sorted(i for i in (gui_id, cli_id) if i)
            check(ids and ids == list(range(previous + 1, previous + 1 + len(ids))),
                  "unexpected snapshot sequence")
            previous = ids[-1]
            pairs.append([gui_id, cli_id])
        child.stdin.close()
        check(child.wait(timeout=5) == 0, "Desktop fixture failed")
        return dict(snapshot_ids=pairs, gui_ok=sum(bool(g) for g, _ in pairs),
                    cli_ok=sum(bool(c) for _, c in pairs), both=sum(bool(g and c) for g, c in pairs))
    finally:
        subprocess.run(["umount", endpoint], check=True, timeout=5)
        endpoint.rmdir()
