#!/usr/bin/env python3
"""Derive the disposable no-NIC guest disk; never mount or modify the runner."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

# Reuse the already-tested GPT/ext inspection helpers without executing its CLI.
spec = importlib.util.spec_from_file_location(
    "inspect_ubuntu_media", Path(__file__).with_name("inspect-ubuntu-media.py")
)
inspection = importlib.util.module_from_spec(spec)
spec.loader.exec_module(inspection)
run = inspection.run
UNIT = "systemd-networkd-wait-online.service"
MASK = "/etc/systemd/system/" + UNIT
MAX_VHDX = 2 * 1024**3


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def mask_wait_online(part):
    if not inspection.exists(part, "/etc/systemd/system"):
        raise ValueError("systemd configuration directory missing")
    if not inspection.exists(part, "/usr/lib/systemd/system/" + UNIT):
        raise ValueError("expected vendor wait-online unit missing")
    if inspection.exists(part, MASK):
        raise ValueError("refusing to replace an existing guest override")
    run(["debugfs", "-w", "-R", f"symlink {MASK} /dev/null", str(part)])
    stat = run(["debugfs", "-R", f"stat {MASK}", str(part)])
    if not (re.search(rb"Type:\s+symlink\b", stat)
            and b'Fast link dest: "/dev/null"' in stat):
        raise ValueError("guest mask verification failed")
    # No repairs: refuse an inconsistent filesystem rather than publishing it.
    run(["e2fsck", "-fn", str(part)], timeout=90)


def derive(source, destination):
    if destination.exists() or source.resolve() == destination.resolve():
        raise ValueError("refusing existing or aliased output")
    before = digest(source)
    info = json.loads(run(["qemu-img", "info", "-f", "vhdx", "--output=json", str(source)]))
    size = info["virtual-size"]
    if not 0 < size <= inspection.MAX_SIZE or info.get("backing-filename"):
        raise ValueError("unexpected source disk geometry")
    with tempfile.TemporaryDirectory(prefix="lanlink-offline-derive-", dir=destination.parent) as tmp:
        root = Path(tmp)
        raw = root / "media.raw"
        run(["qemu-img", "convert", "-f", "vhdx", "-O", "raw", str(source), str(raw)], timeout=120)
        if raw.stat().st_size != size:
            raise ValueError("raw length mismatch")
        layout = inspection.partitions(
            json.loads(run(["sfdisk", "--json", str(raw)]))["partitiontable"], size
        )
        selected = []
        for index, (offset, length) in enumerate(layout):
            kind = run(["blkid", "-p", "-O", str(offset), "-S", str(length), "-o", "value",
                        "-s", "TYPE", str(raw)], allow_missing=True).strip()
            if kind not in (b"ext2", b"ext3", b"ext4"):
                continue
            part = root / f"part-{index}.raw"
            run(["dd", f"if={raw}", f"of={part}", "bs=4M", "iflag=skip_bytes,count_bytes",
                 f"skip={offset}", f"count={length}", "conv=sparse", "status=none"], timeout=90)
            if part.stat().st_size != length:
                raise ValueError("partition copy length mismatch")
            if inspection.exists(part, "/etc/os-release") or inspection.exists(part, "/usr/lib/os-release"):
                selected.append((offset, length, part))
            else:
                part.unlink()
        if len(selected) != 1:
            raise ValueError("expected exactly one guest root")
        offset, length, part = selected[0]
        mask_wait_online(part)
        # Copy the exact modified partition back, including zero blocks; never change GPT.
        run(["dd", f"if={part}", f"of={raw}", "bs=4M", "oflag=seek_bytes",
             f"seek={offset}", "conv=notrunc", "status=none"], timeout=90)
        if raw.stat().st_size != size or part.stat().st_size != length:
            raise ValueError("derived geometry changed")
        derived = root / "derived.vhdx"
        run(["qemu-img", "convert", "-f", "raw", "-O", "vhdx",
             "-o", "subformat=dynamic,block_size=2097152", str(raw), str(derived)], timeout=120)
        final_info = json.loads(run(["qemu-img", "info", "-f", "vhdx", "--output=json", str(derived)]))
        if (final_info["virtual-size"] != size or final_info.get("backing-filename")
                or not 0 < derived.stat().st_size < MAX_VHDX):
            raise ValueError("derived VHDX bounds")
        run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "vhdx", str(raw), str(derived)], timeout=120)
        if digest(source) != before:
            raise ValueError("source disk changed")
        # Publish only once all checks succeed; the caller's work directory is disposable.
        os.replace(derived, destination)
    print("[PASS] offline-only guest wait-online mask verified; source VHDX unchanged; derived sectors verified", flush=True)
    print(f"offline_source_sha256={before} offline_derived_sha256={digest(destination)}", flush=True)


class DeriveTests(unittest.TestCase):
    def test_mask_exact_symlink_and_refuse_existing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fs = root / "fs"
            (fs / "etc/systemd/system").mkdir(parents=True)
            (fs / "usr/lib/systemd/system").mkdir(parents=True)
            vendor = fs / "usr/lib/systemd/system" / UNIT
            vendor.write_text("[Service]\nExecStart=/bin/true\n", encoding="ascii")
            part = root / "part.raw"
            with part.open("wb") as target:
                target.truncate(32 * 1024**2)
            run(["mke2fs", "-q", "-F", "-t", "ext4", "-d", str(fs), str(part)])
            mask_wait_online(part)
            self.assertEqual(run(["debugfs", "-R", f"cat /usr/lib/systemd/system/{UNIT}", str(part)]),
                             vendor.read_bytes())
            with self.assertRaises(ValueError):
                mask_wait_online(part)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--source", type=Path)
    parser.add_argument("--destination", type=Path)
    args = parser.parse_args()
    if args.self_test:
        return 0 if unittest.TextTestRunner(verbosity=2).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(DeriveTests)
        ).wasSuccessful() else 1
    if (os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_OS") != "Linux"
            or os.environ.get("LANLINK_RUNNER_ENVIRONMENT") != "github-hosted"
            or args.source is None or args.destination is None):
        parser.error("requires explicitly authorized hosted Linux CI")
    try:
        derive(args.source.resolve(), args.destination.resolve())
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.TimeoutExpired) as error:
        print(f"[FAIL] offline disk derivation category={type(error).__name__}", flush=True)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
