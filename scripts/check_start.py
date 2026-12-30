"""Open the Windows app twice, as someone does who forgot it is in the tray.

    python -I scripts/check_start.py path/to/syncmax.exe

Passes when the second start shows the first one's window and ends, when a
start at sign-in (--minimised) ends without showing it, and when a start
with another home is left alone. Up to 0.2.21 the second start said that
Syncmax cannot start. About 30 seconds; windows open and close meanwhile.

Every start here uses an empty home of its own (SYNCMAX_HOME), so an
installed Syncmax is never touched.
"""

import argparse
import ctypes
import os
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes
from pathlib import Path

user32 = ctypes.WinDLL("user32")
user32.FindWindowExW.restype = wintypes.HWND
user32.FindWindowExW.argtypes = [
    wintypes.HWND,
    wintypes.HWND,
    wintypes.LPCWSTR,
    wintypes.LPCWSTR,
]
user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
user32.IsWindowVisible.argtypes = [wintypes.HWND]
user32.IsIconic.argtypes = [wintypes.HWND]
user32.GetWindowThreadProcessId.argtypes = [
    wintypes.HWND,
    ctypes.POINTER(wintypes.DWORD),
]
SW_HIDE, SW_MINIMIZE = 0, 6
WAIT = 15


def window(pid: int) -> int | None:
    """The main window of process `pid`, shown or not."""
    at = None
    while at := user32.FindWindowExW(None, at, "FLUTTER_RUNNER_WIN32_WINDOW", None):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(at, ctypes.byref(owner))
        if owner.value == pid:
            return at
    return None


def until(what, seconds: float = WAIT):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if found := what():
            return found
        time.sleep(0.1)
    return None


def shown(at: int) -> bool:
    return bool(user32.IsWindowVisible(at)) and not user32.IsIconic(at)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("exe", type=Path)
    exe = ap.parse_args().exe.resolve()
    started: list[subprocess.Popen] = []
    bad = 0

    def start(home: Path, *args: str) -> subprocess.Popen:
        env = {**os.environ, "SYNCMAX_HOME": str(home)}
        started.append(subprocess.Popen([exe, *args], env=env))
        return started[-1]

    def check(name: str, ok: bool) -> None:
        nonlocal bad
        bad += not ok
        print("ok  " if ok else "FAIL", name, flush=True)

    def ended(p: subprocess.Popen) -> bool:
        return until(lambda: p.poll() is not None) is not None and p.returncode == 0

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        home, other = Path(tmp, "one"), Path(tmp, "two")
        try:
            first = start(home)
            at = until(lambda: (w := window(first.pid)) and shown(w) and w)
            if not at:
                sys.exit("the first start showed no window")
            time.sleep(2)  # until its core has the home

            for name, how in (("hidden", SW_HIDE), ("minimised", SW_MINIMIZE)):
                user32.ShowWindow(at, how)
                again = start(home)
                back = until(lambda: shown(at), 8)
                check(f"a second start shows the {name} window", bool(back))
                check("and ends", ended(again))
                again.kill()

            user32.ShowWindow(at, SW_HIDE)
            check("a second start at sign-in ends", ended(start(home, "--minimised")))
            check("and shows nothing", not shown(at))

            elsewhere = start(other)
            own = until(lambda: (w := window(elsewhere.pid)) and shown(w))
            check("another home gets its own window", bool(own))
            check("and the first stays hidden", not shown(at))

            # Quit and opened again at once: the old one is still closing.
            late = start(home)
            time.sleep(1)
            first.kill()
            opened = until(lambda: (w := window(late.pid)) and shown(w))
            check("a start while the first one closes opens Syncmax", bool(opened))
        finally:
            for p in started:
                p.kill()
                p.wait()
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
