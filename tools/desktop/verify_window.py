"""Actual Linux Release GUI on a private Xvfb without a session bus or tray."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time


def wait_for(proc, condition, message):
    deadline = time.monotonic() + 8
    while not condition():
        if proc.poll() is not None or time.monotonic() > deadline:
            raise AssertionError(f"{message}, status={proc.poll()}, windows={windows()}")
        time.sleep(0.05)


def windows():
    tree = subprocess.check_output(["xwininfo", "-root", "-tree"], text=True, timeout=3)
    return [line for line in tree.splitlines() if '"LanLink"' in line]


def exercise(binary, env, state, expected_logs=None):
    restore = state / "restore"
    with subprocess.Popen([binary], env=env, stdin=subprocess.DEVNULL) as owner:
        try:
            wait_for(owner, lambda: any("713x493" in row for row in windows()),
                     "normal GUI failed to restore saved geometry")
            if expected_logs is not None:
                def recorded():
                    return any(b"event=status_checked " in log.read_bytes()
                               for log in expected_logs.glob("lanlink-desktop-*.log"))

                wait_for(owner, recorded, "missing desktop status log in selected directory")
            # Pause only this test's child so we can observe the marker before
            # the owner consumes it. No access to existing Desktop processes.
            owner.send_signal(signal.SIGSTOP)
            status = Path(f"/proc/{owner.pid}/status")
            wait_for(owner, lambda: status.read_text().split("State:")[1].strip().startswith("T"),
                     "owner did not stop")
            second = subprocess.run([binary], env=env, stdin=subprocess.DEVNULL,
                                    capture_output=True, timeout=4)
            if second.returncode or second.stdout or second.stderr or not restore.is_dir():
                raise AssertionError("duplicate did not hand off to the primary")
            owner.send_signal(signal.SIGCONT)
            wait_for(owner, lambda: not restore.exists(), "restore request not consumed")
            if len(windows()) != 1 or owner.poll() is not None:
                raise AssertionError("expected exactly one live window")
        finally:
            if owner.poll() is None:
                owner.kill()
            owner.wait(timeout=3)


def main():
    env = os.environ.copy()
    env.pop("WAYLAND_DISPLAY", None)
    with tempfile.TemporaryDirectory(prefix="lanlink-window-") as folder:
        root = Path(folder)
        state = root / "lanlink" / "desktop"
        state.mkdir(parents=True, mode=0o700)
        (state / "window.v1").write_text("v1 713 493 33 41")
        env.update(XDG_STATE_HOME=folder, LANLINK_LOG_DIR=str(root / "logs"),
                   DBUS_SESSION_BUS_ADDRESS="unix:path=" + str(root / "absent"),
                   WINIT_X11_SCALE_FACTOR="1")
        prefs = state / "preferences"
        exercise(sys.argv[1], env, state)
        if prefs.exists():
            raise AssertionError("startup created preferences without a save action")
        prefs.mkdir(mode=0o700)
        settings = prefs / "settings.json"
        sentinel = b"private-preference-fixture"
        for version in (9, 1):
            content = (b'{"version":%d,"theme":"dark","message_alerts":true,"nickname":"%s"}'
                       % (version, sentinel))
            settings.write_bytes(content)
            settings.chmod(0o600)
            exercise(sys.argv[1], env, state)
            if settings.read_bytes() != content:
                raise AssertionError("startup rewrote preferences")
        custom = root / "private-desktop-logs"
        forced = root / "forced-logs"
        data = {"version": 1, "log_directory": str(custom), "log_level": "off",
                "nickname": sentinel.decode()}
        settings.write_text(json.dumps(data), encoding="utf-8")
        exercise(sys.argv[1], dict(env, LANLINK_LOG_DIR=str(forced), LANLINK_LOG_LEVEL="INFO"),
                 state, forced)
        if custom.exists():
            raise AssertionError("environment overrides touched the saved directory")

        local = env.copy()
        local.pop("LANLINK_LOG_LEVEL", None)
        local.pop("LANLINK_LOG_DIR", None)
        exercise(sys.argv[1], local, state)
        if custom.exists():
            raise AssertionError("Off created a saved log directory")
        data["log_level"] = "info"
        settings.write_text(json.dumps(data), encoding="utf-8")
        exercise(sys.argv[1], local, state, custom)
        if custom.stat().st_mode & 0o777 != 0o700:
            raise AssertionError("custom logs directory is not private")
        for log in root.rglob("*.log"):
            raw = log.read_bytes()
            if sentinel in raw or os.fsencode(root) in raw:
                raise AssertionError("private preference or path reached desktop logs")
        print("[PASS] 04B4 Release custom logs, Off, environment precedence and privacy", flush=True)
        print("[PASS] 04A Release startup preserved absent, future and current preferences", flush=True)
    print("[PASS] 02D Release Xvfb without tray, geometry, duplicate restore and crash restart",
          flush=True)


if __name__ == "__main__":
    main()
