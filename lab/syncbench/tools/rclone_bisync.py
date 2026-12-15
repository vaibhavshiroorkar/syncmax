"""rclone bisync: two devices that each sync to one shared cloud folder.

The cloud stand-in is `rclone serve webdav` on loopback. Each device runs bisync
against it, the way a phone and a laptop would each sync to the same Drive.
"""

from __future__ import annotations

import subprocess
from pathlib import Path

from ..proxy import free_port
from .base import SyncTool, kill_tree, run_checked, wait_for_port


class RcloneBisync(SyncTool):
    name = "rclone-bisync"
    binary = "rclone"
    setup_note = (
        "Each device runs `rclone bisync` against a WebDAV cloud stand-in "
        "(rclone serve webdav, vendor=rclone so modtimes and hashes work). "
        "One sync round is a, then b, then a again. Default bisync flags."
    )

    def __init__(self, work: Path) -> None:
        super().__init__(work)
        self.cloud = work / "cloud"
        self.cloud.mkdir(exist_ok=True)
        self._port = free_port()
        self.server: subprocess.Popen | None = None
        self.remote = ""
        self.needs_resync = {"a": True, "b": True}

    @property
    def backend_port(self) -> int:
        return self._port

    def version(self) -> str:
        return run_checked(["rclone", "version"]).splitlines()[0]

    def start(self, proxy_port: int) -> None:
        log = (self.work / "rclone-serve.log").open("a", encoding="utf-8")
        self.server = subprocess.Popen(
            ["rclone", "serve", "webdav", str(self.cloud), "--addr", f"127.0.0.1:{self._port}"],
            stdout=log,
            stderr=subprocess.STDOUT,
        )
        wait_for_port(self._port)
        self.remote = f":webdav,url='http://127.0.0.1:{proxy_port}',vendor=rclone:"

    def sync(self) -> None:
        for side in ("a", "b", "a"):
            self._bisync(side)

    def _bisync(self, side: str) -> None:
        local = self.a if side == "a" else self.b
        cmd = [
            "rclone",
            "bisync",
            str(local),
            self.remote,
            "--workdir",
            str(self.work / f"bisync-state-{side}"),
            "-v",
        ]
        if self.needs_resync[side]:
            cmd.append("--resync")
        out = run_checked(cmd)
        (self.work / f"bisync-{side}.log").open("a", encoding="utf-8").write(out)
        self.needs_resync[side] = False

    def stop(self) -> None:
        if self.server is not None:
            kill_tree(self.server)
