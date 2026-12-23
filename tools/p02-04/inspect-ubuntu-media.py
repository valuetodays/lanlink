#!/usr/bin/env python3
"""Read-only static inspection of the signed disposable guest image, never mount it."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

MAX_SIZE = 16 * 1024**3
CONFIG_KEYS = ("HYPERV", "HYPERV_STORAGE", "HYPERV_UTILS", "SCSI", "BLK_DEV_SD", "VIRTIO_BLK")
MODULES = ("hv_vmbus", "hv_storvsc", "hv_utils", "sd_mod", "scsi_mod", "virtio_blk")
VERSION = re.compile(r"[A-Za-z0-9][A-Za-z0-9.+_~-]{0,100}")


def run(argv, timeout=30, allow_missing=False):
    completed = subprocess.run(argv, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=timeout)
    if completed.returncode != 0 and not (allow_missing and completed.returncode == 2):
        raise RuntimeError(f"{Path(argv[0]).name} failed (exit {completed.returncode})")
    return completed.stdout


def partitions(table, length):
    if table["label"] != "gpt" or table["unit"] != "sectors":
        raise ValueError("expected GPT sector layout")
    sector = table.get("sectorsize", 512)
    entries = table["partitions"]
    if sector not in (512, 4096) or not 1 <= len(entries) <= 16:
        raise ValueError("invalid partition count or sector size")
    ranges = sorted((p["start"] * sector, p["size"] * sector) for p in entries)
    end = 0
    for start, size in ranges:
        if start < end or not 0 < size <= length or start + size > length:
            raise ValueError("overlapping or out-of-bounds partitions")
        end = start + size
    return ranges


def config_flags(data):
    values = {}
    for key in CONFIG_KEYS:
        match = re.search(rb"(?m)^CONFIG_" + key.encode() + rb"=([ym])$", data)
        values[key] = match[1].decode() if match else "not_set"
    return values


def module_flags(data):
    return {name: bool(re.search(rb"(?:^|/)" + name.encode() + rb"\.ko(?:\.(?:xz|zst|gz))?(?:\r?$)", data, re.M))
            for name in MODULES}


def storage_ready(flags, modules):
    required = {"HYPERV": "hv_vmbus", "HYPERV_STORAGE": "hv_storvsc",
                "SCSI": "scsi_mod", "BLK_DEV_SD": "sd_mod"}
    return all(flags.get(key) == "y" or
               (flags.get(key) == "m" and modules.get(module, False))
               for key, module in required.items())


def list_names(part, path):
    data = run(["debugfs", "-R", f"ls -p {path}", str(part)]).decode("utf-8", "replace")
    return {line.split("/")[5] for line in data.splitlines()
            if line.startswith("/") and len(line.split("/")) >= 7}


def exists(part, path):
    return b"Inode:" in run(["debugfs", "-R", f"stat {path}", str(part)])


def inspect(vhdx, require_storage=False):
    with tempfile.TemporaryDirectory(prefix="lanlink-static-") as tmp:
        root = Path(tmp)
        raw = root / "media.raw"
        info = json.loads(run(["qemu-img", "info", "-f", "vhdx", "--output=json", str(vhdx)]))
        size = info["virtual-size"]
        if not 0 < size <= MAX_SIZE or info.get("backing-filename"):
            raise ValueError("VHDX bounds or backing file refused")
        run(["qemu-img", "convert", "-f", "vhdx", "-O", "raw", str(vhdx), str(raw)], timeout=120)
        if raw.stat().st_size != size:
            raise ValueError("raw length mismatch")
        table = json.loads(run(["sfdisk", "--json", str(raw)]))["partitiontable"]
        layout = partitions(table, size)
        print(f"gpt_partitions={len(layout)} virtual_bytes={size}", flush=True)
        roots = 0
        ext_count = 0
        kernels = set()
        storage_qualified = set()
        for index, (start, length) in enumerate(layout):
            kind = run(["blkid", "-p", "-O", str(start), "-S", str(length), "-o", "value",
                        "-s", "TYPE", str(raw)], allow_missing=True).strip()
            # Only ext filesystems are inspected; no other partitions are mounted or executed.
            if kind not in (b"ext2", b"ext3", b"ext4"):
                continue
            ext_count += 1
            part = root / f"part-{index}.raw"
            run(["dd", f"if={raw}", f"of={part}", "bs=4M", "iflag=skip_bytes,count_bytes",
                 f"skip={start}", f"count={length}", "conv=sparse", "status=none"], timeout=90)
            if part.stat().st_size != length:
                raise ValueError("partition copy length mismatch")
            if exists(part, "/etc/os-release") or exists(part, "/usr/lib/os-release"):
                roots += 1
                cloud = exists(part, "/usr/bin/cloud-init")
                disabled = exists(part, "/etc/cloud/cloud-init.disabled")
                print(f"cloud_init_binary={str(cloud).lower()} cloud_init_disabled_file={str(disabled).lower()}", flush=True)
            for folder in ("/", "/boot"):
                names = list_names(part, folder)
                for name in sorted(names):
                    if not name.startswith("config-") or not VERSION.fullmatch(name[7:]):
                        continue
                    version = name[7:]
                    initrd_name = "initrd.img-" + version
                    kernel_name = "vmlinuz-" + version
                    if kernel_name not in names:
                        continue
                    if version in kernels:
                        raise ValueError("ambiguous kernel version")
                    kernels.add(version)
                    if len(kernels) > 4:
                        raise ValueError("kernel inspection bound exceeded")
                    prefix = folder.rstrip("/")
                    cfg = run(["debugfs", "-R", f"cat {prefix}/{name}", str(part)])
                    flags = config_flags(cfg)
                    print("kernel_version=" + version + " " + " ".join(f"config_{k.lower()}={v}" for k,v in flags.items()), flush=True)
                    if initrd_name not in names:
                        print("initrd_present=false", flush=True)
                        qualified = storage_ready(flags, {})
                        print(f"hyperv_storage_prerequisite={str(qualified).lower()}", flush=True)
                        if qualified:
                            storage_qualified.add(version)
                        continue
                    initrd = root / f"initrd-{index}-{len(kernels)}"
                    run(["debugfs", "-R", f"dump {prefix}/{initrd_name} {initrd}", str(part)], timeout=60)
                    if not initrd.is_file() or not 0 < initrd.stat().st_size <= 512 * 1024**2:
                        raise ValueError("initrd missing or outside bound")
                    modules = module_flags(run(["lsinitramfs", str(initrd)], timeout=60))
                    print("initrd_present=true " + " ".join(f"initrd_{k}={str(v).lower()}" for k,v in modules.items()), flush=True)
                    qualified = storage_ready(flags, modules)
                    print(f"hyperv_storage_prerequisite={str(qualified).lower()}", flush=True)
                    if qualified:
                        storage_qualified.add(version)
                    initrd.unlink()
            part.unlink()
        if roots != 1 or not kernels:
            raise ValueError("did not identify unique root and at least one boot kernel")
        print(f"[PASS] read-only image inspection roots={roots} ext_partitions={ext_count} kernels={len(kernels)}", flush=True)
        if require_storage:
            if storage_qualified != kernels:
                raise ValueError("not all discovered kernels satisfy Hyper-V early storage prerequisites")
            print("[PASS] all discovered kernels satisfy Hyper-V early storage prerequisites", flush=True)


class StaticTests(unittest.TestCase):
    def test_partition_bounds(self):
        table = {"label":"gpt", "unit":"sectors", "partitions":[{"start":1,"size":5},{"start":6,"size":4}]}
        self.assertEqual(partitions(table, 5120), [(512,2560),(3072,2048)])
        table["partitions"][1]["start"] = 5
        with self.assertRaises(ValueError):
            partitions(table, 5120)

    def test_module_and_config_flags(self):
        flags = config_flags(b"CONFIG_HYPERV=y\nCONFIG_HYPERV_STORAGE=m\n# CONFIG_HYPERV_UTILS is not set\n")
        self.assertEqual((flags["HYPERV"], flags["HYPERV_STORAGE"], flags["HYPERV_UTILS"]), ("y","m","not_set"))
        mods = module_flags(b"usr/lib/modules/version/kernel/hv_vmbus.ko.zst\nusr/lib/hv_storvsc.ko.xz\nnot_hv_utils.ko\n")
        self.assertTrue(mods["hv_vmbus"])
        self.assertTrue(mods["hv_storvsc"])
        self.assertFalse(mods["hv_utils"])


    def test_storage_prerequisite(self):
        flags = {"HYPERV": "m", "HYPERV_STORAGE": "m", "SCSI": "y", "BLK_DEV_SD": "y"}
        self.assertFalse(storage_ready(flags, {}))
        self.assertFalse(storage_ready(flags, {"hv_vmbus": True}))
        self.assertTrue(storage_ready(flags, {"hv_vmbus": True, "hv_storvsc": True}))
        self.assertTrue(storage_ready(dict.fromkeys(flags, "y"), {}))
        self.assertFalse(storage_ready(dict.fromkeys(flags, "not_set"), {}))
        self.assertFalse(storage_ready(dict(flags, SCSI="m"), {"hv_vmbus": True, "hv_storvsc": True}))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--vhdx", type=Path)
    parser.add_argument("--require-hyperv-storage", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        return 0 if unittest.TextTestRunner(verbosity=2).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(StaticTests)).wasSuccessful() else 1
    if (os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_OS") != "Linux"
            or os.environ.get("LANLINK_RUNNER_ENVIRONMENT") != "github-hosted" or args.vhdx is None):
        parser.error("requires explicitly authorized hosted Linux CI")
    try:
        inspect(args.vhdx.resolve(), require_storage=args.require_hyperv_storage)
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.TimeoutExpired) as error:
        print(f"[FAIL] static image inspection category={type(error).__name__}", flush=True)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
