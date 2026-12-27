"""On a candidate change only, download the two pinned ZIPs and run local preflight."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import verify


def main():
    env = os.environ
    token = env.pop("GH_TOKEN")
    if env["GITHUB_ACTIONS"] != "true" or env["RUNNER_ENVIRONMENT"] != "github-hosted":
        raise ValueError("hosted CI only")
    repo = env["GITHUB_REPOSITORY"]
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo):
        raise ValueError("invalid repository")
    pin = json.loads((verify.HERE / "candidate.json").read_text(encoding="utf-8"))[verify.p01.TARGET]
    verify.validate(pin)
    with tempfile.TemporaryDirectory() as tmp:
        archives = []
        for kind in ("product", "desktop"):
            archive = Path(tmp) / (kind + ".zip")
            item = pin[kind]
            url = f"https://api.github.com/repos/{repo}/actions/artifacts/{item['artifact']}/zip"
            verify.desktop.transport.download_zip(url, token, archive)
            archives.append(archive)
            print(f"[PASS] downloaded {kind} artifact={item['artifact']}", flush=True)
        output = Path(tmp) / "report.json"
        subprocess.run([sys.executable, str(verify.HERE / "verify.py"), *archives, "--preflight",
                        "--isolated-account", "--rounds", "3", "--report", str(output)],
                       check=True, timeout=180)
        report = json.loads(output.read_text(encoding="utf-8"))
        if (report["pair"] != "pass" or report["disabled_ipc"] != "pass"
                or report["network"] != "not_run" or report["commit"] != pin["commit"]
                or report["exit"] != 0 or len(report["round_seconds"]) != 3):
            raise ValueError("preflight mismatch")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, ValueError, OSError, RuntimeError, verify.p01.Failure, subprocess.SubprocessError):
        sys.exit("[FAIL] pinned candidate download or preflight")
