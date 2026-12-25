"""Open a release APK the way a phone gets it: as an update.

    python -I scripts/check_apk.py NEW.apk --from PREVIOUS.apk

Installs the previous release on the test emulator, adds a folder, updates
to the new APK and opens it. Passes when that folder shows on the home screen. 0.2.8 was
published without this and never got past its logo. About a minute.

It runs the arm64 file itself: the emulator image (Android 14, x86_64)
translates arm64. The app and its data on that emulator are erased.
"""

import argparse
import os
import re
import subprocess
import sys
import time
from pathlib import Path

SERIAL = "emulator-5560"  # the AVD syncmax_spike_api34, never a real phone
PKG = "dev.syncmax.syncmax"
DUMP = "/data/local/tmp/check_apk.xml"
FOLDER = "Documents/Syncmax"  # as the folder's card shows it
ADB = Path(os.environ["LOCALAPPDATA"]) / "Android/Sdk/platform-tools/adb.exe"


def adb(*args: str, check: bool = True) -> str:
    run = subprocess.run(
        [ADB, "-s", SERIAL, *args],
        capture_output=True,
        encoding="utf-8",
        errors="replace",
        timeout=120,
    )
    if check and run.returncode != 0:
        sys.exit(f"adb {' '.join(args)} failed: {run.stdout}{run.stderr}")
    return run.stdout


def screen() -> dict[str, tuple[int, int]]:
    """Every text on screen with the middle of its box."""
    # Removed first: a failed dump would leave the last screen's file.
    xml = adb(
        "shell",
        f"rm -f {DUMP}; uiautomator dump {DUMP} >/dev/null 2>&1; cat {DUMP}",
        check=False,
    )
    found = {}
    for node in re.findall(r"<node [^>]*>", xml):
        text = re.search(r' text="([^"]*)"', node)[1]
        text = text or re.search(r'content-desc="([^"]*)"', node)[1]
        x1, y1, x2, y2 = map(int, re.findall(r"\d+", re.search(r'bounds="([^"]*)"', node)[1]))
        if text:
            found[text] = ((x1 + x2) // 2, (y1 + y2) // 2)
    return found


def log() -> str:
    lines = adb("logcat", "-d", "-s", "flutter:E", "AndroidRuntime:E", "syncmax:*", check=False)
    return "\n" + "\n".join(line[:300] for line in lines.splitlines()[-15:])


def install(apk: Path, *flags: str) -> None:
    adb("install", *flags, "--abi", "arm64-v8a", str(apk))


def open_app() -> None:
    adb("shell", "am", "force-stop", PKG)
    adb("logcat", "-c")
    adb("shell", "am", "start", "-n", f"{PKG}/.MainActivity")


def translator_stuck() -> bool:
    """The emulator's arm64 translator can hang a helper process that the
    app starts (iroh runs `ip`), and the app then waits for it. Phones have
    no translator. A healthy helper is gone within milliseconds."""
    if len(adb("shell", "pidof", PKG, check=False).split()) < 2:
        return False
    time.sleep(2)
    return len(adb("shell", "pidof", PKG, check=False).split()) >= 2


def drive(goal: str, *buttons: str) -> None:
    """Open the app and tap whichever button shows until some text on
    screen contains `goal`."""
    open_app()
    reopened = 0
    moved = time.monotonic()
    last: set[str] = set()
    while True:
        seen = screen()
        if any(goal in text for text in seen):
            return
        if set(seen) != last:
            last, moved = set(seen), time.monotonic()
        if translator_stuck() and reopened < 15:
            reopened += 1
            print(f"emulator: its arm64 translator hung, opening again ({reopened})")
            open_app()
            moved = time.monotonic()
            continue
        button = next((b for b in buttons if b in seen), None)
        if button:
            adb("shell", "input", "tap", *map(str, seen[button]))
        if time.monotonic() - moved > 25:
            sys.exit(f"FAILED: no {goal!r}; on screen: {list(seen)}{log()}")
        time.sleep(1)


def main() -> None:
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("new", type=Path)
    args.add_argument("--from", dest="old", type=Path, required=True)
    a = args.parse_args()
    if adb("shell", "getprop", "sys.boot_completed", check=False).strip() != "1":
        sys.exit(f"{SERIAL} is not running: start the AVD syncmax_spike_api34 on port 5560")

    adb("uninstall", PKG, check=False)
    adb("shell", "mkdir", "-p", f"/sdcard/{FOLDER}")
    install(a.old)
    # "Allow" is the notification question, which can cover the folder.
    drive(FOLDER, "Allow", "Continue", "Add folder", "USE THIS FOLDER", "ALLOW")

    install(a.new, "-r")
    drive(FOLDER, "Allow")
    version = re.search(r"versionName=(\S+)", adb("shell", "dumpsys", "package", PKG))[1]
    print(f"{a.new.name}: {version} opened as an update of {a.old.name}, folder still there")


if __name__ == "__main__":
    main()
