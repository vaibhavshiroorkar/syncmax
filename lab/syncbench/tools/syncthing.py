"""Syncthing: two real instances on loopback, peer to peer, default folder settings.

Discovery, relays and NAT traversal are off so the only path between the devices
is the counting proxy. Device a dials b through the proxy; b has no address for a.
"""

from __future__ import annotations

import json
import logging
import os
import secrets
import subprocess
import threading
import time
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

from ..proxy import free_port
from ..tree import listing, snapshot
from .base import SyncError, SyncTool, kill_tree, run_checked, wait_for_port

FOLDER_ID = "bench"
log = logging.getLogger("syncbench")
_OPTIONS = {
    "globalAnnounceEnabled": "false",
    "localAnnounceEnabled": "false",
    "relaysEnabled": "false",
    "natEnabled": "false",
    "urAccepted": "-1",
    "crashReportingEnabled": "false",
    "startBrowser": "false",
    "autoUpgradeIntervalH": "0",
}


class Syncthing(SyncTool):
    name = "syncthing"
    binary = "syncthing"
    setup_note = (
        "Two instances, folder type send-receive, default versioning (none). "
        "Scans triggered through the REST API instead of the 10 s file watcher delay."
    )

    def __init__(self, work: Path) -> None:
        super().__init__(work)
        self.homes = {s: work / f"home-{s}" for s in "ab"}
        self.gui = {s: free_port() for s in "ab"}
        self.listen = {s: free_port() for s in "ab"}
        self.apikey = secrets.token_hex(16)
        self.procs: dict[str, subprocess.Popen] = {}
        self.ids: dict[str, str] = {}
        self.env = {**os.environ, "STNODEFAULTFOLDER": "1", "STNOUPGRADE": "1"}

    @property
    def backend_port(self) -> int:
        return self.listen["b"]

    def version(self) -> str:
        return run_checked(["syncthing", "--version"]).split(" (")[0]

    def start(self, proxy_port: int) -> None:
        for side in "ab":
            home = str(self.homes[side])
            run_checked(["syncthing", "generate", f"--home={home}", "--no-port-probing"], self.env)
            self._patch_config(side)
            self.ids[side] = run_checked(["syncthing", "device-id", f"--home={home}"]).strip()
            self._launch(side)
        self._post(
            "a",
            "/rest/config/devices",
            {
                "deviceID": self.ids["b"],
                "name": "b",
                "addresses": [f"tcp://127.0.0.1:{proxy_port}"],
            },
        )
        self._post(
            "b",
            "/rest/config/devices",
            {
                "deviceID": self.ids["a"],
                "name": "a",
                "addresses": ["dynamic"],
            },
        )
        for side, path in (("a", self.a), ("b", self.b)):
            self._post(
                side,
                "/rest/config/folders",
                {
                    "id": FOLDER_ID,
                    "label": FOLDER_ID,
                    "path": str(path),
                    "type": "sendreceive",
                    "devices": [{"deviceID": self.ids["a"]}, {"deviceID": self.ids["b"]}],
                    "rescanIntervalS": 3600,
                    "fsWatcherEnabled": False,
                },
            )
        self._wait_connected()

    def sync(self, timeout: float = 900) -> None:
        for side in "ab":
            self._scan_in_background(side)
        deadline = time.monotonic() + timeout
        stable = 0
        while time.monotonic() < deadline:
            time.sleep(0.25)
            if self._both_idle() and listing(self.a) == listing(self.b):
                stable += 1
                if stable >= 3 and snapshot(self.a) == snapshot(self.b):
                    return
            else:
                stable = 0
        raise SyncError(f"syncthing did not converge within {timeout}s")

    def _scan_in_background(self, side: str) -> None:
        """POST /rest/db/scan blocks until the scan ends, which can take minutes on
        a cold disk. Fire it from a thread; sync() judges progress by polling."""

        def scan() -> None:
            try:
                self._request(side, f"/rest/db/scan?folder={FOLDER_ID}", "POST", None, timeout=900)
            except OSError as exc:
                log.warning("syncthing %s scan request failed: %s", side, exc)

        threading.Thread(target=scan, daemon=True).start()

    def go_offline(self) -> None:
        self._shutdown("b")

    def go_online(self) -> None:
        self._launch("b")
        self._wait_connected()

    def stop(self) -> None:
        for side in list(self.procs):
            self._shutdown(side)

    def _patch_config(self, side: str) -> None:
        path = self.homes[side] / "config.xml"
        tree = ET.parse(path)
        root = tree.getroot()
        for folder in root.findall("folder"):
            root.remove(folder)
        options = root.find("options")
        for el in options.findall("listenAddress"):
            options.remove(el)
        listen = ET.SubElement(options, "listenAddress")
        listen.text = f"tcp://127.0.0.1:{self.listen[side]}"
        for key, value in _OPTIONS.items():
            el = options.find(key)
            if el is None:
                el = ET.SubElement(options, key)
            el.text = value
        tree.write(path, encoding="utf-8", xml_declaration=False)

    def _launch(self, side: str) -> None:
        log = (self.work / f"syncthing-{side}.log").open("a", encoding="utf-8")
        self.procs[side] = subprocess.Popen(
            [
                "syncthing",
                "serve",
                f"--home={self.homes[side]}",
                "--no-browser",
                "--no-restart",
                "--no-upgrade",
                f"--gui-address=http://127.0.0.1:{self.gui[side]}",
                f"--gui-apikey={self.apikey}",
                "--log-file=-",
            ],
            stdout=log,
            stderr=subprocess.STDOUT,
            env=self.env,
        )
        wait_for_port(self.gui[side])
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            try:
                self._get(side, "/rest/system/ping")
                return
            except OSError:
                time.sleep(0.2)
        raise SyncError(f"syncthing {side} API never answered")

    def _shutdown(self, side: str) -> None:
        proc = self.procs.pop(side, None)
        if proc is None:
            return
        try:
            self._post(side, "/rest/system/shutdown", None)
            proc.wait(timeout=20)
        except (OSError, subprocess.TimeoutExpired):
            kill_tree(proc)

    def _wait_connected(self, timeout: float = 60) -> None:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            conns = self._get("a", "/rest/system/connections")["connections"]
            if conns.get(self.ids["b"], {}).get("connected"):
                return
            time.sleep(0.25)
        raise SyncError("syncthing devices never connected")

    def _both_idle(self) -> bool:
        for side in "ab":
            try:
                st = self._get(side, f"/rest/db/status?folder={FOLDER_ID}")
            except TimeoutError:
                return False  # the API stalls while Syncthing hashes; that means busy
            if st["state"] != "idle" or st["needTotalItems"] != 0:
                return False
        return True

    def _request(
        self, side: str, path: str, method: str, body: object | None, timeout: float = 30
    ) -> object:
        data = None if body is None else json.dumps(body).encode("utf-8")
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.gui[side]}{path}",
            data=data,
            method=method,
            headers={"X-API-Key": self.apikey, "Content-Type": "application/json"},
        )
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read()
        return json.loads(raw) if raw.strip() else None

    def _get(self, side: str, path: str) -> dict:
        return self._request(side, path, "GET", None)

    def _post(self, side: str, path: str, body: object | None) -> None:
        self._request(side, path, "POST", body)
