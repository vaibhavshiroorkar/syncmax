"""Unison: two-way sync between a local root and a remote root over a socket.

Device b is served by `unison -socket` on loopback, so updates to b cross the
network and Unison can use its rsync-style delta transfer.
"""

from __future__ import annotations

import os
import subprocess
from pathlib import Path

from ..proxy import free_port
from .base import SyncError, SyncTool, kill_tree, run_checked, wait_for_port

# Unison exit codes: 0 all done, 1 some files skipped (e.g. conflicts in batch
# mode), 2 non-fatal failures, 3 fatal error.
_SKIPPED = 1


class Unison(SyncTool):
    name = "unison"
    binary = "unison"
    setup_note = (
        "Client syncs local root a with root b served by `unison -socket` on loopback. "
        "Flags: -batch -auto -times. Conflict handling left at its default."
    )

    def __init__(self, work: Path) -> None:
        super().__init__(work)
        self._port = free_port()
        self.server: subprocess.Popen | None = None
        self.remote_root = ""
        self.skipped_last_run = False

    @property
    def backend_port(self) -> int:
        return self._port

    def version(self) -> str:
        return run_checked(["unison", "-version"]).strip()

    def _env(self, role: str) -> dict[str, str]:
        state = self.work / f"unison-{role}"
        state.mkdir(exist_ok=True)
        return {
            **os.environ,
            "UNISON": str(state),
            "HOME": str(self.work),
            "USERPROFILE": str(self.work),
        }

    def start(self, proxy_port: int) -> None:
        log = (self.work / "unison-server.log").open("a", encoding="utf-8")
        self.server = subprocess.Popen(
            ["unison", "-socket", str(self._port), "-listen", "127.0.0.1"],
            stdout=log,
            stderr=subprocess.STDOUT,
            cwd=self.work,
            env=self._env("server"),
        )
        wait_for_port(self._port)
        self.remote_root = f"socket://127.0.0.1:{proxy_port}/{self.b.as_posix()}"

    def sync(self) -> None:
        cmd = [
            "unison",
            str(self.a),
            self.remote_root,
            "-batch",
            "-auto",
            "-times",
            "-perms",
            "0",
            "-confirmbigdel=false",
            "-ui",
            "text",
        ]
        result = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            env=self._env("client"),
            timeout=900,
            check=False,
        )
        (self.work / "unison-client.log").open("a", encoding="utf-8").write(
            result.stdout + result.stderr
        )
        self.skipped_last_run = result.returncode == _SKIPPED
        if result.returncode not in (0, _SKIPPED):
            raise SyncError(f"unison exited {result.returncode}: {result.stderr[-800:]}")

    def stop(self) -> None:
        if self.server is not None:
            kill_tree(self.server)
