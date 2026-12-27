"""Exercise the real Linux StatusNotifier menu on a fresh private session bus."""
import os
import subprocess
import sys
import tempfile
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

WATCHER = "org.kde.StatusNotifierWatcher"
ITEM = "org.kde.StatusNotifierItem"


class Watcher(dbus.service.Object):
    target = None

    @dbus.service.method(WATCHER, in_signature="s", out_signature="", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, value, sender=None):
        if value.startswith("/"):
            self.target = (sender, str(value))
        else:
            self.target = (str(value), "/StatusNotifierItem")

    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        if interface == WATCHER and name == "IsStatusNotifierHostRegistered":
            return dbus.Boolean(True)
        raise dbus.exceptions.DBusException("unknown watcher property")


def main():
    if os.environ.get("LANLINK_TEST_TRAY") != "private":
        raise RuntimeError("private tray controller required")
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    name = dbus.service.BusName(WATCHER, bus, do_not_queue=True)
    watcher = Watcher(name, "/StatusNotifierWatcher")
    context = GLib.MainContext.default()
    with tempfile.TemporaryFile() as log:
        proc = subprocess.Popen(
            [sys.argv[1], "--ignored", "--exact", "shell::tray::tests::private_menu", "--nocapture"],
            stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
        )
        try:
            deadline = time.monotonic() + 14

            def wait(condition):
                while not condition():
                    if proc.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError("menu child failed or timed out")
                    context.iteration(False)
                    time.sleep(0.01)

            def output():
                return os.pread(log.fileno(), 16384, 0)

            wait(lambda: watcher.target is not None)
            service, path = watcher.target
            props = dbus.Interface(bus.get_object(service, path), "org.freedesktop.DBus.Properties")
            menu_path = props.Get(ITEM, "Menu", timeout=3)
            menu = dbus.Interface(bus.get_object(service, menu_path), "com.canonical.dbusmenu")
            _, layout = menu.GetLayout(0, -1, ["label"], timeout=3)
            entries = {str(row[1]["label"]): row[0] for row in layout[2]}
            expected = {"Show LanLink": 2, "Minimize": 1, "Exit Desktop...": 4}
            if entries.keys() != expected.keys():
                raise RuntimeError("unexpected tray menu")
            for label, action in expected.items():
                menu.Event(entries[label], "clicked", dbus.Int32(0), dbus.UInt32(0), timeout=3)
                marker = f"TRAY_ACTION_{action}".encode()
                wait(lambda: marker in output())
            if proc.wait(timeout=4) != 0 or b"1 passed; 0 failed" not in output():
                raise RuntimeError("tray assertions failed")
        except Exception:
            print(os.pread(log.fileno(), 16384, 0).decode(errors="replace"), flush=True)
            raise
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5)
    print("[PASS] 02D private StatusNotifier registration and Show, Minimize, Exit menu actions")


if __name__ == "__main__":
    main()
