"""Read only the foreground Daemon started by the current test."""
import os
from pathlib import Path


def linux_sample(pid):
    folder = Path("/proc") / str(pid)
    rss = next(line for line in (folder / "status").read_text().splitlines()
               if line.startswith("VmRSS:"))
    # Field 3 (state) follows the closing parenthesis of the command name.
    fields = (folder / "stat").read_text().rsplit(")", 1)[1].split()
    cpu = (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
    return len(list((folder / "fd").iterdir())), int(rss.split()[1]), cpu


def windows_sample(pid):
    import ctypes as c
    from ctypes import wintypes as w

    class Counters(c.Structure):
        _fields_ = [("cb", w.DWORD), ("faults", w.DWORD), ("peak", c.c_size_t),
                    ("working_set", c.c_size_t), ("pool_and_pagefile", c.c_size_t * 6)]

    kernel = c.WinDLL("kernel32", use_last_error=True)

    def api(name, result, *types):
        function = getattr(kernel, name)
        function.argtypes = types
        function.restype = result
        return function

    def checked(value):
        if not value:
            raise c.WinError(c.get_last_error())
        return value

    open_process = api("OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)
    close = api("CloseHandle", w.BOOL, w.HANDLE)
    read_count = api("GetProcessHandleCount", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))
    read_memory = api("K32GetProcessMemoryInfo", w.BOOL, w.HANDLE, c.POINTER(Counters), w.DWORD)
    read_times = api("GetProcessTimes", w.BOOL, w.HANDLE, *([c.POINTER(w.FILETIME)] * 4))
    handle = checked(open_process(0x0400 | 0x0010, False, pid))
    try:
        count, memory = w.DWORD(), Counters()
        memory.cb = c.sizeof(memory)
        times = [w.FILETIME() for _ in range(4)]
        checked(read_count(handle, c.byref(count)))
        checked(read_memory(handle, c.byref(memory), memory.cb))
        checked(read_times(handle, *(c.byref(t) for t in times)))
        ticks = sum((t.dwHighDateTime << 32) + t.dwLowDateTime for t in times[2:])
        return count.value, memory.working_set // 1024, ticks / 10_000_000
    finally:
        checked(close(handle))


def sample(child):
    if child.poll() is not None:
        raise RuntimeError("daemon already exited")
    data = windows_sample(child.pid) if os.name == "nt" else linux_sample(child.pid)
    if child.poll() is not None or min(data[:2]) <= 0:
        raise RuntimeError("invalid daemon sample")
    return data
