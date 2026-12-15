"""What every tool under test must provide, plus process helpers they share."""

from __future__ import annotations

import os
import socket
import subprocess
import time
from abc import ABC, abstractmethod
from pathlib import Path


class SyncError(RuntimeError):
    """The tool failed or did not converge in time."""


class SyncTool(ABC):
    """Two simulated devices, a and b, kept in sync by one tool.

    The harness puts a CountingProxy in front of `backend_port`, then calls
    start(proxy_port). All traffic between the devices (or to the cloud stand-in)
    must go through proxy_port.
    """

    name: str
    binary: str
    setup_note: str
    # A live tool syncs on its own when a file changes, without waiting for
    # sync(). The harness then opens the timed window before the change, so
    # traffic sent while it hashes the expected tree still counts.
    live: bool = False
    # "udp" puts a UdpCountingProxy in front of backend_port instead of TCP.
    transport: str = "tcp"

    def __init__(self, work: Path) -> None:
        self.work = work
        self.a = work / "a"
        self.b = work / "b"
        for d in (self.a, self.b):
            d.mkdir(parents=True, exist_ok=True)

    @property
    @abstractmethod
    def backend_port(self) -> int: ...

    @abstractmethod
    def start(self, proxy_port: int) -> None: ...

    @abstractmethod
    def sync(self) -> None:
        """Block until both devices hold the same files, or raise SyncError."""

    @abstractmethod
    def stop(self) -> None: ...

    @abstractmethod
    def version(self) -> str: ...

    def counted_bytes(self) -> int | None:
        """A running total of bytes the tool itself says it moved, if it reports one."""
        return None

    def go_offline(self) -> None:
        """Take device b offline. Tools that only sync on demand need nothing here."""

    def go_online(self) -> None:
        """Bring device b back."""


def wait_for_port(port: int, timeout: float = 30.0) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=1):
                return
        except OSError:
            time.sleep(0.2)
    raise SyncError(f"nothing listening on port {port} after {timeout}s")


def kill_tree(proc: subprocess.Popen) -> None:
    """Stop a process and everything it spawned."""
    if proc.poll() is not None:
        return
    if os.name == "nt":
        subprocess.run(
            ["taskkill", "/T", "/F", "/PID", str(proc.pid)],
            capture_output=True,
            check=False,
        )
    else:
        proc.kill()
    proc.wait(timeout=10)


def run_checked(cmd: list[str], env: dict[str, str] | None = None, timeout: float = 600) -> str:
    result = subprocess.run(
        cmd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        env=env,
        timeout=timeout,
        check=False,
    )
    if result.returncode != 0:
        raise SyncError(f"{cmd[0]} exited {result.returncode}: {result.stderr[-800:]}")
    return result.stdout + result.stderr
