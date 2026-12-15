"""Syncmax: two daemons on loopback over iroh (QUIC over UDP), relays off.

Device a dials b through the UDP counting proxy; b only accepts. Pairing runs
once at start, directly between the two, before any scenario is timed. The
daemons scan on file-watcher events; nothing triggers them by hand.

Build first: `cargo build --release -p syncmax-cli`. The adapter uses
target/release/syncmax, or the path in $SYNCMAX_BIN.
"""

from __future__ import annotations

import json
import os
import socket
import subprocess
import time
from pathlib import Path

from ..tree import listing
from .base import SyncError, SyncTool, run_checked

_EXE = "syncmax.exe" if os.name == "nt" else "syncmax"
_DEFAULT_BIN = Path(__file__).resolve().parents[3] / "target" / "release" / _EXE


class Syncmax(SyncTool):
    name = "syncmax"
    binary = os.environ.get("SYNCMAX_BIN", str(_DEFAULT_BIN))
    transport = "udp"
    live = True  # the daemon syncs on its own when a file changes
    setup_note = (
        "Two daemons, default settings (30-day history, mass-change guard on), "
        "iroh with relays and address lookup off. Scans start from the file watcher."
    )

    def __init__(self, work: Path) -> None:
        super().__init__(work)
        self.homes = {s: work / f"home-{s}" for s in "ab"}
        self.listen = {s: free_port_udp() for s in "ab"}
        self.procs: dict[str, subprocess.Popen] = {}
        self.ids: dict[str, str] = {}

    @property
    def backend_port(self) -> int:
        return self.listen["b"]

    def version(self) -> str:
        return run_checked([self.binary, "--version"]).strip()

    def _cmd(self, side: str, *args: str) -> list[str]:
        return [self.binary, "--home", str(self.homes[side]), *args]

    def start(self, proxy_port: int) -> None:
        for side in "ab":
            out = run_checked(
                self._cmd(
                    side, "init", "--name", side, "--listen", f"127.0.0.1:{self.listen[side]}"
                )
            )
            self.ids[side] = out.split()[1]
        run_checked(self._cmd("a", "folder", "add", str(self.a), "--name", "bench"))
        listener = subprocess.Popen(
            self._cmd("b", "pair", "listen", "--path", str(self.b)),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
        )
        code = listener.stdout.readline().strip()
        if not code.startswith("syncmax:"):
            listener.kill()
            raise SyncError(f"syncmax pair listen printed {code!r}: {listener.stderr.read()}")
        run_checked(self._cmd("a", "pair", "dial", code))
        _, err = listener.communicate(timeout=60)
        if listener.returncode != 0:
            raise SyncError(f"syncmax pair listen failed: {err[-800:]}")
        self._route_through_proxy(proxy_port)
        for side in "ab":
            self._launch(side)
        self._wait_connected()

    def _route_through_proxy(self, proxy_port: int) -> None:
        """a dials b at the proxy; b never dials a, so every byte crosses it."""
        for side, addr, dial in (("a", f"127.0.0.1:{proxy_port}", True), ("b", None, False)):
            path = self.homes[side] / "config.json"
            cfg = json.loads(path.read_text(encoding="utf-8"))
            for peer in cfg["peers"]:
                peer["addr"] = addr
                peer["dial"] = dial
            path.write_text(json.dumps(cfg, indent=2), encoding="utf-8")

    def _launch(self, side: str) -> None:
        log = (self.work / f"syncmax-{side}.log").open("a", encoding="utf-8")
        self.procs[side] = subprocess.Popen(
            self._cmd(side, "run", "--stop-on-stdin-close"),
            stdin=subprocess.PIPE,
            stdout=log,
            stderr=subprocess.STDOUT,
        )

    def _status(self, side: str) -> dict | None:
        files = list((self.homes[side] / "status").glob("*.json"))
        if len(files) != 1:
            return None
        try:
            return json.loads(files[0].read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return None  # caught mid-rename; the next poll reads it

    def _linked(self) -> bool:
        for side, other in (("a", "b"), ("b", "a")):
            s = self._status(side)
            if s is None or not any(
                p["device"] == self.ids[other] and p["connected"] for p in s["peers"]
            ):
                return False
        return True

    def _settled(self) -> bool:
        sa, sb = self._status("a"), self._status("b")
        if sa is None or sb is None:
            return False
        return (
            self._linked()
            and sa["idle"]
            and sb["idle"]
            and sa["state_hash"] == sb["state_hash"]
            and all(p["caught_up"] for s in (sa, sb) for p in s["peers"])
        )

    def _check_alive(self) -> None:
        for side, proc in self.procs.items():
            if proc.poll() is not None:
                raise SyncError(f"syncmax daemon {side} exited {proc.returncode}")

    def _wait_connected(self, timeout: float = 30) -> None:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            self._check_alive()
            if self._linked():
                return
            time.sleep(0.05)
        raise SyncError(f"syncmax daemons did not connect within {timeout}s")

    def sync(self, timeout: float = 900) -> None:
        deadline = time.monotonic() + timeout
        stable = 0
        while time.monotonic() < deadline:
            time.sleep(0.05)
            self._check_alive()
            if self._settled() and self._same_trees():
                stable += 1
                # Two quiet polls 50 ms apart. No content hash here: it takes
                # about 2 s a tree on the full dataset, and the harness compares
                # contents after the window anyway. A stale "settled" cannot
                # end the wait early: in scenario 1 b's listing differs until
                # the files land; in 2 to 4 the harness hashes for about 2 s
                # after the change, well past the daemon's 300 ms watcher
                # delay; in 5 and 6 b must reconnect and catch up first.
                if stable >= 2:
                    return
            else:
                stable = 0
        raise SyncError(f"syncmax did not converge within {timeout}s")

    def _same_trees(self) -> bool:
        try:
            return listing(self.a) == listing(self.b)
        except FileNotFoundError:
            return False  # a file moved while we listed: still syncing

    def counted_bytes(self) -> int:
        """iroh's UDP payload bytes on a, sent plus received, over every link
        this run. On loopback iroh's holepunching can open a second path
        straight to b's socket, which skips the proxy; this count covers both
        paths. The daemon rewrites its status every 250 ms, so wait for one
        written after this call: an older one misses the last packets."""
        asked = time.time_ns()
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            files = list((self.homes["a"] / "status").glob("*.json"))
            fresh = len(files) == 1 and files[0].stat().st_mtime_ns > asked
            s = self._status("a") if fresh else None
            if s is not None:
                return s["udp_tx"] + s["udp_rx"]
            time.sleep(0.02)
        raise SyncError("syncmax daemon a wrote no status for 5 s")

    def go_offline(self) -> None:
        self._shutdown("b")

    def go_online(self) -> None:
        # Launch only. Syncmax starts syncing the moment the link is up, so
        # waiting for the link here would do part of the work before the
        # harness starts its clock and its byte count. The clock then
        # covers reconnecting too, which is what scenario 6's target means.
        self._launch("b")

    def stop(self) -> None:
        for side in list(self.procs):
            self._shutdown(side)

    def _shutdown(self, side: str) -> None:
        proc = self.procs.pop(side, None)
        if proc is None or proc.poll() is not None:
            return
        proc.stdin.close()  # the daemon closes its links and exits
        try:
            proc.wait(timeout=20)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=10)
            raise SyncError(f"syncmax daemon {side} did not stop cleanly") from None


def free_port_udp() -> int:
    """A free UDP port on loopback (iroh listens on UDP)."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]
