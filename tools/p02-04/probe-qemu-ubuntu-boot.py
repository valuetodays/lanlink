#!/usr/bin/env python3
"""Offline QEMU UEFI control for the exact Hyper-V media; no guest networking."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time
import unittest

MAX_SERIAL = 4 * 1024 * 1024
SIGNALS = {
    "kernel": b"Linux version",
    "panic": b"Kernel panic",
    "root_wait": b"Waiting for root device",
    "initramfs": b"(initramfs)",
    "systemd": b"systemd[1]",
    "cloud_init": b"cloud-init",
    "nocloud": b"DataSourceNoCloud",
    "panic_vfs": b"VFS: Unable to mount root fs",
    "panic_init": b"Attempted to kill init",
    "no_init": b"No working init found",
    "oom": b"Out of memory",
    "root_unknown_block": b"unknown-block(",
    "storage": b"hv_storvsc",
    "vmbus": b"hv_vmbus",
    "systemd_failed": b"Failed to start",
    "systemd_dependency": b"Dependency failed",
    "emergency": b"emergency mode",
    "systemd_wait": b"A start job is running",
    "cloud_local": b"cloud-init-local.service",
    "cloud_failed": b"Failed to start cloud-init",
    "cloud_disabled": b"cloud-init is disabled",
}



# Only fixed labels and observer-monotonic timestamps leave the guest console.
TIMING_PATTERNS = {
    name: re.compile(pattern, re.IGNORECASE)
    for name, pattern in json.loads(
        Path(__file__).with_name("ubuntu-boot-timing-patterns.json").read_text(encoding="utf-8")
    ).items()
}
ANSI_CSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")


def observe_timing(data, elapsed_ms, first):
    clean = ANSI_CSI.sub("", data.decode("ascii", errors="replace"))
    for name, pattern in TIMING_PATTERNS.items():
        if name not in first and pattern.search(clean):
            first[name] = elapsed_ms


def report_timing(first):
    for name, elapsed_ms in sorted(first.items(), key=lambda pair: (pair[1], pair[0])):
        print(f"boot_timing stage={name} host_elapsed_ms={elapsed_ms}", flush=True)
    print("boot_timing_unobserved=" + ",".join(sorted(set(TIMING_PATTERNS) - first.keys())), flush=True)


def marker(data, expected):
    # A complete standalone runtime line, never a command echo or prefix.
    return expected in data.splitlines()[:-1] or (
        data.endswith((b"\r", b"\n")) and expected in data.splitlines()
    )


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def verify_media(media):
    if {p.name for p in media.iterdir()} != {"guest.vhdx", "seed.iso", "SHA256SUMS"}:
        raise ValueError("unexpected media entries")
    if any(not p.is_file() or p.is_symlink() for p in media.iterdir()):
        raise ValueError("non-regular media entry")
    lines = (media / "SHA256SUMS").read_text(encoding="ascii").splitlines()
    if len(lines) != 2:
        raise ValueError("invalid manifest length")
    hashes = {}
    for line in lines:
        match = re.fullmatch(r"([0-9a-f]{64})  (guest\.vhdx|seed\.iso)", line)
        if not match or match[2] in hashes:
            raise ValueError("invalid manifest entry")
        hashes[match[2]] = match[1]
    for name, expected in hashes.items():
        if digest(media / name) != expected:
            raise ValueError("media checksum mismatch")
    return hashes


def control(media, nonce):
    before = verify_media(media)
    print("[PASS] exact media manifest and SHA256", flush=True)
    expected = f"LANLINK_GUEST_BOOT nonce={nonce} os=ubuntu-24.04 kernel=Linux nic=loopback-only".encode("ascii")
    data = b""
    result = "timeout"
    first = {}
    with tempfile.TemporaryDirectory(prefix="lanlink-qemu-") as temp:
        root = Path(temp)
        overlay = root / "guest.qcow2"
        serial = root / "serial.txt"
        vars_file = root / "vars.fd"
        # Guest writes only to a disposable overlay; the uploaded VHDX stays pristine.
        subprocess.run(
            ["qemu-img", "create", "-q", "-f", "qcow2", "-F", "vhdx",
             "-b", str(media / "guest.vhdx"), str(overlay)],
            check=True, timeout=30, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        shutil.copyfile("/usr/share/OVMF/OVMF_VARS_4M.fd", vars_file)
        argv = [
            "qemu-system-x86_64", "-machine", "q35,accel=tcg", "-cpu", "max",
            "-smp", "2", "-m", "1024", "-nodefaults", "-nic", "none",
            "-display", "none", "-monitor", "none", "-no-reboot",
            "-drive", "if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd",
            "-drive", f"if=pflash,format=raw,file={vars_file}",
            "-drive", f"if=none,format=qcow2,id=os,file={overlay}",
            "-device", "virtio-blk-pci,drive=os,bootindex=1",
            "-drive", f"if=none,id=seed,format=raw,media=cdrom,readonly=on,file={media / 'seed.iso'}",
            "-device", "ide-cd,drive=seed",
            "-serial", f"file:{serial}",
        ]
        print("[START] QEMU TCG UEFI control; no NIC", flush=True)
        start = time.monotonic()
        process = subprocess.Popen(argv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            while time.monotonic() - start < 240:
                if serial.exists():
                    with serial.open("rb") as source:
                        data = source.read(MAX_SERIAL + 1)
                if len(data) > MAX_SERIAL:
                    result = "serial_limit"
                    break
                elapsed_ms = int((time.monotonic() - start) * 1000)
                observe_timing(data, elapsed_ms, first)
                if marker(data, expected):
                    first["runtime_marker"] = elapsed_ms
                    result = "marker"
                    break
                if process.poll() is not None:
                    result = "process_exit"
                    break
                time.sleep(0.5)
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)
        report_timing(first)
        print(f"serial_bytes={len(data)} serial_end={result} "
              + " ".join(f"{key}_text={str(value in data).lower()}" for key, value in SIGNALS.items()), flush=True)
        print(f"[END] QEMU elapsed={time.monotonic() - start:.3f}s", flush=True)
    if verify_media(media) != before:
        raise ValueError("source media changed")
    print("[PASS] guest process stopped, temporary overlay removed, source media unchanged", flush=True)
    print(f"qemu_ubuntu_guest_os_booted={str(result == 'marker').lower()}", flush=True)
    print("windows_guest_os_booted=false\nlan_test_executed=false", flush=True)
    return 0 if result == "marker" else 1


class MarkerTests(unittest.TestCase):
    def test_exact_line(self):
        for data in (b"nonce\n", b"before\r\nnonce\r\nafter", b"nonce\r\n"):
            self.assertTrue(marker(data, b"nonce"))

    def test_incomplete_or_echo_rejected(self):
        for data in (b"nonce", b"echo nonce\n", b"nonce-extra\n", b"other\nnonce"):
            self.assertFalse(marker(data, b"nonce"))

    def test_timing_allowlist(self):
        first = {}
        observe_timing(b"private unrelated text\nStarting \x1b[1msystemd-networkd-wait-online.service\x1b[0m\n", 500, first)
        observe_timing(b"Starting systemd-networkd-wait-online.service\n", 900, first)
        observe_timing(b"Failed to start Wait for Network to be Configured.\nCloud-init v. 24 running 'init' at time", 120500, first)
        self.assertEqual(first, {"network_wait_start": 500, "network_wait_failed": 120500, "cloud_init_network_running": 120500})

    def test_media_verification(self):
        with tempfile.TemporaryDirectory() as temp:
            media = Path(temp)
            for name in ("guest.vhdx", "seed.iso"):
                (media / name).write_bytes(name.encode())
            (media / "SHA256SUMS").write_text(
                "".join(f"{digest(media / name)}  {name}\n" for name in ("guest.vhdx", "seed.iso")),
                encoding="ascii",
            )
            self.assertEqual(len(verify_media(media)), 2)
            (media / "seed.iso").write_bytes(b"changed")
            with self.assertRaises(ValueError):
                verify_media(media)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--hosted-experiment", action="store_true")
    parser.add_argument("--media", type=Path)
    args = parser.parse_args()
    if args.self_test:
        return 0 if unittest.TextTestRunner(verbosity=2).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(MarkerTests)
        ).wasSuccessful() else 1
    run_id = os.environ.get("GITHUB_RUN_ID", "")
    attempt = os.environ.get("GITHUB_RUN_ATTEMPT", "")
    if (not args.hosted_experiment or args.media is None
            or os.environ.get("GITHUB_ACTIONS") != "true"
            or os.environ.get("LANLINK_RUNNER_ENVIRONMENT") != "github-hosted"
            or os.environ.get("RUNNER_OS") != "Linux"
            or not re.fullmatch(r"[0-9]+", run_id)
            or not re.fullmatch(r"[0-9]+", attempt)):
        parser.error("requires explicitly authorized hosted Linux CI")
    return control(args.media.resolve(), f"{run_id}-{attempt}")


if __name__ == "__main__":
    raise SystemExit(main())
