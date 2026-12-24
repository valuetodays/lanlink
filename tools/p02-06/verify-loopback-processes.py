"""Bounded multi-process loopback check using the real Rust core transport."""
import contextlib
import datetime
from pathlib import Path
import queue
import socket
import subprocess
import sys
import threading
import time

WAIT = 8


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


class Peer:
    def __init__(self, binary, port):
        self.child = subprocess.Popen(
            [str(binary), str(port)], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True, encoding="utf-8", bufsize=1,
        )
        self.responses = queue.Queue()
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def _read(self):
        for line in self.child.stdout:
            self.responses.put(line.strip())
        self.responses.put(None)

    def response(self):
        try:
            line = self.responses.get(timeout=WAIT)
        except queue.Empty:
            raise RuntimeError("peer response deadline") from None
        require(line is not None, "peer exited without response")
        return line

    def command(self, message, expected):
        self.child.stdin.write(message + "\n")
        self.child.stdin.flush()
        require(self.response() == expected, "unexpected peer response")

    def close(self):
        if self.child.poll() is None:
            self.child.kill()
        self.child.wait(timeout=WAIT)
        self.child.stdin.close()
        self.reader.join(timeout=WAIT)
        require(not self.reader.is_alive(), "peer reader did not exit")
        self.child.stdout.close()


@contextlib.contextmanager
def peer(binary, port=0):
    process = Peer(binary, port)
    try:
        ready = process.response().split()
        require(len(ready) == 2 and ready[0] == "READY", "peer did not bind")
        process.port = int(ready[1])
        require(0 < process.port <= 65535 and (port == 0 or port == process.port),
                "wrong bound port")
        yield process
    finally:
        process.close()


def exchange(sender, receiver, packet, command):
    sender.command(f"send {receiver.port} {packet} {command}", "SENT")
    receiver.command("receive", f"DATA {sender.port} {packet} {command}")


def stop(process):
    process.command("stop", "STOPPED")
    require(process.child.wait(timeout=WAIT) == 0, "graceful stop failed")


def verify(binary):
    with peer(binary) as a, peer(binary) as b, peer(binary) as c:
        require(len({a.port, b.port, c.port}) == 3, "ports overlap")
        exchange(a, b, 1, 1)
        c.command("receive", "TIMEOUT")
        exchange(b, a, 2, 3)
        exchange(c, b, 1, 1)
        exchange(a, b, 3, 2)
        print("[PASS] B three processes, distinct source ports, ENTRY/ANSENTRY/EXIT, idle peer quiet",
              flush=True)

        conflict = subprocess.run([str(binary), str(b.port)], capture_output=True,
                                  text=True, timeout=WAIT)
        require(conflict.returncode == 3 and conflict.stdout.strip() == "ADDR_IN_USE"
                and not conflict.stderr, "duplicate bind not rejected")
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as raw:
            raw.bind(("127.0.0.1", 0))
            raw.settimeout(WAIT)
            port = raw.getsockname()[1]
            prefix = b"1:4:fixture:host:1:probe:\0\xff"
            oversized = prefix.ljust(8193, b"x")
            require(raw.sendto(oversized, ("127.0.0.1", b.port)) == len(oversized),
                    "oversize send failed")
            b.command("receive", f"OVERSIZED {port} 8193")
            invalid = b"not-an-envelope"
            require(raw.sendto(invalid, ("127.0.0.1", b.port)) == len(invalid),
                    "invalid send failed")
            b.command("receive", f"INVALID {port}")
        exchange(a, b, 5, 1)
        print("[PASS] B duplicate bind, oversize/malformed rejection, valid recovery", flush=True)

        b.child.kill()
        require(b.child.wait(timeout=WAIT) != 0, "forced exit not observed")
        with peer(binary, b.port) as recovered:
            exchange(a, recovered, 6, 1)
            exchange(recovered, c, 7, 3)
            stop(recovered)
        with peer(binary, b.port) as restarted:
            exchange(c, restarted, 8, 1)
            stop(restarted)
        stop(a)
        stop(c)
        print("[PASS] B owned forced exit, same-port rebind, graceful exit, second rebind", flush=True)


def main():
    require(len(sys.argv) == 2, "explicit fixture binary required")
    binary = Path(sys.argv[1]).resolve(strict=True)
    started = time.monotonic()
    code = 1
    print("[START]", datetime.datetime.now(datetime.timezone.utc).isoformat(), flush=True)
    try:
        verify(binary)
        code = 0
    finally:
        print("[END]", datetime.datetime.now(datetime.timezone.utc).isoformat(),
              f"elapsed={time.monotonic() - started:.3f}s exit={code}", flush=True)


if __name__ == "__main__":
    main()
