"""EXP-15 common candidate self-test report contract; no LAN/IPC."""
import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time


class Failure(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Failure(message)


def unique_object(pairs):
    obj = {}
    for key, value in pairs:
        require(key not in obj, "duplicate JSON key")
        obj[key] = value
    return obj


def decode(raw):
    require(len(raw) <= 65536, "report exceeds 64 KiB")
    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=unique_object)
    except (UnicodeError, ValueError):
        raise Failure("invalid UTF-8 JSON report") from None


def expected_steps():
    fixture = Path(__file__).with_name("scenario.json").read_bytes()
    scenario = decode(fixture)
    require(type(scenario["schema"]) is int and scenario["schema"] == 1,
            "unexpected scenario schema")
    return scenario


def verify_report(raw, candidate, mode):
    result = decode(raw)
    fixture = expected_steps()
    require(isinstance(result, dict) and set(result) ==
            {"schema", "scenario", "candidate", "mode", "steps"}, "unexpected report fields")
    require(type(result["schema"]) is int and result["schema"] == 1,
            "unsupported report schema")
    require(result["candidate"] == candidate and result["mode"] == mode
            and result["scenario"] == fixture["scenario"], "report identity mismatch")
    require(isinstance(result["steps"], list), "steps must be an array")
    expected = [dict(action=step["action"], observed=step["expected"])
                for step in fixture["steps"]]
    require(result["steps"] == expected, "scenario observations differ")
    return len(expected)


def run_candidate(command, candidate, mode, timeout):
    # Only launch an explicitly supplied, owned experiment binary. No shell,
    # production daemon, IPC or networking is used by this harness.
    require(mode in {"headless", "windowed"}, "invalid mode")
    require(1 <= timeout <= 60, "timeout must be 1..60 seconds")
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="lanlink-exp15-") as directory:
        try:
            result = subprocess.run(
                [*command, "--prototype-self-test", "--mode", mode],
                cwd=directory, stdin=subprocess.DEVNULL,
                capture_output=True, timeout=timeout, check=False)
        except subprocess.TimeoutExpired:
            raise Failure("candidate timed out") from None
        except OSError:
            raise Failure("candidate launch failed") from None
    require(result.returncode == 0, "candidate nonzero exit")
    count = verify_report(result.stdout, candidate, mode)
    return count, time.monotonic() - started, len(result.stderr)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--candidate", choices=("egui", "slint", "qt"), required=True)
    parser.add_argument("--mode", choices=("headless", "windowed"), required=True)
    parser.add_argument("--timeout", type=int, default=30)
    args = parser.parse_args()
    start = time.monotonic()
    rc = 1
    print("[START]", datetime.now(timezone.utc).isoformat(), flush=True)
    try:
        binary = args.binary.resolve(strict=True)
        require(binary.is_file(), "candidate must be a regular file")
        size = binary.stat().st_size
        count, elapsed, stderr_bytes = run_candidate(
            [str(binary)], args.candidate, args.mode, args.timeout)
        print(f"[PASS] candidate={args.candidate} mode={args.mode} steps={count} "
              f"process_elapsed={elapsed:.3f}s binary_bytes={size} stderr_bytes={stderr_bytes}")
        rc = 0
    except (Failure, OSError) as error:
        print("[FAIL]", str(error) if isinstance(error, Failure) else "binary unavailable")
    finally:
        print(f"[END] {datetime.now(timezone.utc).isoformat()} "
              f"elapsed={time.monotonic()-start:.3f}s exit={rc}")
    return rc


if __name__ == "__main__":
    sys.exit(main())
