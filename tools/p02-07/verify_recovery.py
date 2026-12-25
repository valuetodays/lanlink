"""P02.07B3: bounded two-host recovery of owned discovery daemons."""
import argparse
import contextlib
from datetime import datetime, timezone
import ipaddress
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time
import zipfile

import verify as v

p01, require, report = v.p01, v.require, v.report
OBSERVER = "p02-recovery-observer"
SUBJECT = "p02-recovery-subject"
HOST = "p02-recovery-lab"
STALE_WAIT = 80
FORGET_WAIT = 320
OBSERVER_LIMIT = 600
# External snapshot polling measures from first observation of the latest
# accepted packet timestamp, not the daemon's private monotonic clock.
STALE_WINDOW = (57, 70)
FORGET_WINDOW = (297, 310)
PRIVATE = tuple(ipaddress.IPv4Network(n) for n in
                ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"))
STATES = ("online", "stale", "online", "stale", "absent", "online", "offline")


def validate(args):
    require(platform.machine().lower() in {"amd64", "x86_64"}
            and (p01.WINDOWS or sys.platform.startswith("linux")), "Windows/Linux x64 required")
    require(args.isolated_account and os.environ.get("GITHUB_ACTIONS") != "true",
            "exclusive test account; real LAN roles prohibited in CI")
    if not p01.WINDOWS:
        require(os.geteuid() != 0, "do not run real LAN roles as root")
    args.name, args.peer_name = ((OBSERVER, SUBJECT) if args.role == "observer"
                                 else (SUBJECT, OBSERVER))
    args.host = args.peer_host = HOST
    args.samples, args.hold_seconds = 1, OBSERVER_LIMIT
    iface, peer = v.validate_network(args)
    require(any(iface.network.subnet_of(n) for n in PRIVATE), "RFC1918 private subnet required")
    return peer


def target(rows, args, peer):
    matches = [row for row in rows if v.matches(row, args.index, peer, args.peer_name, HOST)]
    require(len(matches) <= 1, "duplicate exact peer key")
    return matches[0] if matches else None


def stamp(row):
    secs, nanos = row.get("observed_secs"), row.get("observed_nanos")
    require(type(secs) is int and secs >= 0 and type(nanos) is int and 0 <= nanos < 1000000000,
            "invalid monotonic observation timestamp")
    return secs, nanos


class RecoveryTrace:
    """Strict state progression with timing measured on the observer only."""

    def __init__(self):
        self.index = -1
        self.last_stamp = None
        self.last_seen = None
        self.last_poll = None

    @property
    def complete(self):
        return self.index == len(STATES) - 1

    def observe(self, row, now):
        if self.last_poll is not None:
            require(0 <= now - self.last_poll <= 3.0, "observer polling gap exceeded 3s")
        self.last_poll = now
        state = row.get("state") if row is not None else "absent"
        if self.index == -1 and state == "absent":
            return None
        require(state in {"online", "stale", "absent", "offline"}, "invalid peer state")
        previous = STATES[self.index] if self.index >= 0 else None
        current_stamp = stamp(row) if row is not None else None

        if state == previous:
            if state == "online":
                require(current_stamp >= self.last_stamp, "online observation timestamp regressed")
                if current_stamp != self.last_stamp:
                    self.last_stamp, self.last_seen = current_stamp, now
            elif state == "stale":
                require(current_stamp == self.last_stamp, "stale timestamp changed without online")
            return None

        require(not self.complete and state == STATES[self.index + 1],
                "unexpected peer transition; silence must never be offline")
        self.index += 1
        age = None
        if state == "online":
            if self.last_stamp is not None:
                require(current_stamp > self.last_stamp, "recovery lacked new accepted observation")
            self.last_stamp, self.last_seen = current_stamp, now
        elif state in {"stale", "absent"}:
            require(self.last_seen is not None, "missing online evidence")
            age = now - self.last_seen
            lower, upper = STALE_WINDOW if state == "stale" else FORGET_WINDOW
            require(lower <= age <= upper, "silence transition outside observation window")
            if state == "stale":
                require(current_stamp == self.last_stamp, "stale timestamp changed")
        else:
            require(current_stamp > self.last_stamp, "offline lacked new accepted observation")
        return self.index + 1, state, age


@contextlib.contextmanager
def binaries(artifact):
    with tempfile.TemporaryDirectory(prefix="lanlink-p02-recovery-") as tmp:
        folder = Path(tmp)
        root = folder / "artifact"
        root.mkdir()
        p01.extract(artifact, v.DIGESTS[p01.TARGET], root)
        report(f"commit={v.COMMIT} run={v.RUN} target={p01.TARGET}")
        report(f"os={platform.system()} {platform.release()} python={platform.python_version()}")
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


def observe(cli, daemon, env, folder, args, peer):
    trace = RecoveryTrace()
    with v.daemon_session(cli, daemon, env, folder, v.discover_flags(args, args.name)):
        require(target(v.snapshot(cli, env, "enabled"), args, peer) is None,
                "subject already observed; start observer first")
        report("[READY] start subject now; observation limit=600s")
        deadline = time.monotonic() + OBSERVER_LIMIT
        while time.monotonic() < deadline:
            row = target(v.snapshot(cli, env, "enabled"), args, peer)
            update = trace.observe(row, time.monotonic())
            if update is not None:
                number, state, age = update
                suffix = "" if age is None else f" observed_silence_seconds={age:.3f}"
                report(f"transition={number}/{len(STATES)} state={state}" + suffix)
            if trace.complete:
                break
            time.sleep(0.4)
        require(trace.complete, "recovery sequence incomplete")
    report("[PASS] online/stale/reappeared/stale/forgotten/rediscovered/offline; observer stopped")


def peer_online(cli, env, args, peer, child=None):
    deadline = time.monotonic() + v.DEADLINE
    found = False
    while time.monotonic() < deadline:
        if child is not None:
            require(child.poll() is None, "owned subject exited before injection")
        row = target(v.snapshot(cli, env, "enabled"), args, peer)
        if row is not None and row.get("state") == "online" and time.monotonic() <= deadline:
            found = True
            break
        time.sleep(0.15)
    require(found, "subject did not discover observer")
    # Leave time for the observer to sample the reciprocal online snapshot.
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        if child is not None:
            require(child.poll() is None, "owned subject exited during online dwell")
        row = target(v.snapshot(cli, env, "enabled"), args, peer)
        require(row is not None and row.get("state") == "online", "observer not online during dwell")
        time.sleep(0.3)


def forced_cycle(cli, daemon, env, folder, args, peer, number, silence):
    p01.absent(cli, env)
    with p01.owned_child(daemon, env, ["--foreground", *v.discover_flags(args, args.name)],
                         folder, f"subject-{number}") as (child, out, _):
        p01.ready(child, out)
        peer_online(cli, env, args, peer, child)
        # Do not send normal stop/EXIT and never target any discovered PID.
        require(child.poll() is None, "owned subject exited before forced termination")
        child.kill()
        require(child.wait(timeout=10) != 0, "forced process exit not observed")
        killed = time.monotonic()
    p01.absent(cli, env)
    report(f"[PASS] owned forced exit={number}; no normal stop; waiting {silence}s")
    remaining = killed + silence - time.monotonic()
    if remaining > 0:
        time.sleep(remaining)
    p01.absent(cli, env)
    report(f"forced_exit={number} elapsed_silence={time.monotonic()-killed:.3f}s")


def subject(cli, daemon, env, folder, args, peer):
    forced_cycle(cli, daemon, env, folder, args, peer, 1, STALE_WAIT)
    forced_cycle(cli, daemon, env, folder, args, peer, 2, FORGET_WAIT)
    with v.daemon_session(cli, daemon, env, folder, v.discover_flags(args, args.name)):
        peer_online(cli, env, args, peer)
    report("[PASS] two owned forced exits, two restarts, final graceful stop and absence")


def execute(args):
    peer = validate(args)
    with binaries(args.artifact) as (cli, daemon, env, folder):
        report("role=" + args.role)
        if args.role == "observer":
            observe(cli, daemon, env, folder, args, peer)
        else:
            subject(cli, daemon, env, folder, args, peer)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("--role", choices=("observer", "subject"), required=True)
    for key in ("isolated-account", "authorized-lab", "ack-plaintext"):
        parser.add_argument("--" + key, action="store_true")
    parser.add_argument("--index", type=int, required=True)
    parser.add_argument("--address", required=True)
    parser.add_argument("--peer-ip", required=True)
    args = parser.parse_args()
    started = time.monotonic()
    rc = 1
    report("[START] " + datetime.now(timezone.utc).isoformat())
    try:
        execute(args)
        rc = 0
    except (p01.Failure, KeyboardInterrupt, OSError, ValueError, KeyError,
            zipfile.BadZipFile, subprocess.SubprocessError) as error:
        report("[FAIL] " + (str(error) if isinstance(error, p01.Failure)
                           else type(error).__name__ + " (details omitted)"))
    finally:
        report(f"[END] {datetime.now(timezone.utc).isoformat()} elapsed={time.monotonic()-started:.3f}s exit={rc}")
    return rc


if __name__ == "__main__":
    sys.exit(main())
