"""The six scenarios, run in order on one pair of devices, like a day of real use.

Each scenario changes files, asks the tool to sync, then checks three things:
time taken, bytes on the wire, and whether both devices ended up holding exactly
what a careful human would expect.
"""

from __future__ import annotations

import os
import random
import shutil
import time
from collections.abc import Iterator
from dataclasses import asdict, dataclass
from pathlib import Path

from .proxy import CountingProxy
from .tools.base import SyncError, SyncTool
from .tree import (
    DatasetSpec,
    MiB,
    edit_in_place,
    file_hash,
    find_contents,
    make_dataset,
    snapshot,
    write_random,
)

EDIT_SIZE = 4096


@dataclass
class Outcome:
    scenario: str
    seconds: float
    wire_bytes: int
    converged: bool
    correct: bool
    detail: str
    error: str = ""

    def to_dict(self) -> dict:
        return asdict(self)


class Run:
    """One tool, one pair of devices, the scenario sequence."""

    def __init__(self, tool: SyncTool, proxy: CountingProxy, spec: DatasetSpec) -> None:
        self.tool = tool
        self.proxy = proxy
        self.spec = spec
        self.rng = random.Random(7)

    def _sync(self) -> tuple[float, int, str]:
        self.proxy.take()
        start = time.perf_counter()
        error = ""
        try:
            self.tool.sync()
        except SyncError as exc:
            error = str(exc)
        return time.perf_counter() - start, self.proxy.take(), error

    def _finish(self, name: str, expected: dict[str, str] | None, detail: str,
                timing: tuple[float, int, str], correct: bool | None = None) -> Outcome:
        seconds, wire, error = timing
        sa, sb = snapshot(self.tool.a), snapshot(self.tool.b)
        converged = sa == sb
        if correct is None:
            correct = converged and sa == expected
        return Outcome(name, round(seconds, 2), wire, converged, correct, detail, error)

    def _docs(self) -> list[str]:
        return sorted(p for p in snapshot(self.tool.a) if p.startswith("docs/"))

    def initial(self) -> Outcome:
        make_dataset(self.tool.a, self.spec)
        expected = snapshot(self.tool.a)
        total = sum((self.tool.a / p).stat().st_size for p in expected)
        timing = self._sync()
        return self._finish("1 first sync", expected,
                            f"{len(expected)} files, {total / MiB:.1f} MiB of data", timing)

    def small_edit(self) -> Outcome:
        big = self.tool.a / "big" / "video.bin"
        edit_in_place(big, big.stat().st_size // 2, self.rng.randbytes(EDIT_SIZE))
        expected = snapshot(self.tool.a)
        timing = self._sync()
        detail = f"{EDIT_SIZE // 1024} KiB changed in a {self.spec.big_file_mib} MiB file"
        return self._finish("2 small edit in big file", expected, detail, timing)

    def rename(self) -> Outcome:
        os.rename(self.tool.a / "big", self.tool.a / "big-renamed")
        expected = snapshot(self.tool.a)
        timing = self._sync()
        return self._finish("3 rename folder", expected,
                            f"folder holding the {self.spec.big_file_mib} MiB file renamed", timing)

    def delete(self) -> Outcome:
        victims = self._docs()[::10][:100]
        wanted = {}
        for rel in victims:
            path = self.tool.a / rel
            wanted[file_hash(path)] = path.stat().st_size
            path.unlink()
        expected = snapshot(self.tool.a)
        timing = self._sync()
        recoverable = find_contents([self.tool.work], wanted)
        return self._finish("4 delete files", expected,
                            f"{len(recoverable)}/{len(victims)} deleted files still recoverable "
                            "with default settings", timing)

    def conflict(self) -> Outcome:
        rel = self._docs()[1]
        self.tool.go_offline()
        versions = {}
        for side, root in (("a", self.tool.a), ("b", self.tool.b)):
            write_random(root / rel, 8192, random.Random(side))
            versions[side] = file_hash(root / rel)
        later = time.time() + 5
        os.utime(self.tool.b / rel, (later, later))
        self.tool.go_online()
        timing = self._sync()
        sa, sb = snapshot(self.tool.a), snapshot(self.tool.b)
        kept_a = sorted(s for s, h in versions.items() if h in sa.values())
        kept_b = sorted(s for s, h in versions.items() if h in sb.values())
        stem = Path(rel).stem
        names = sorted(Path(p).name for p in sa if stem in p)
        lost = [s for s in versions if s not in kept_a and s not in kept_b]
        detail = (f"both devices edited {Path(rel).name} while apart. Versions on a: {kept_a}, "
                  f"on b: {kept_b}. Files on a: {names}")
        if getattr(self.tool, "skipped_last_run", False):
            detail += ". Tool skipped the conflict and left it for the user"
        outcome = self._finish("5 conflicting edits", None, detail, timing,
                               correct=not lost and sa == sb)
        if sa != sb:
            self._resolve_by_hand(sa, sb)
        return outcome

    def _resolve_by_hand(self, sa: dict[str, str], sb: dict[str, str]) -> None:
        """Act as the user: keep a's copy of anything still different, so the
        leftover conflict does not spoil the next scenario. Not timed."""
        for rel in set(sa) | set(sb):
            if sa.get(rel) != sb.get(rel) and rel in sa:
                shutil.copy2(self.tool.a / rel, self.tool.b / rel)
        self.tool.sync()

    def offline(self) -> Outcome:
        docs = self._docs()
        a_mod, b_mod, b_del = docs[10:20], docs[30:35], docs[40:45]
        self.tool.go_offline()
        for i in range(100):
            write_random(self.tool.a / "new" / f"n{i:03d}.dat", 4096, self.rng)
        for rel in a_mod:
            write_random(self.tool.a / rel, 2048, self.rng)
        for rel in b_mod:
            write_random(self.tool.b / rel, 2048, self.rng)
        for rel in b_del:
            (self.tool.b / rel).unlink()
        expected = snapshot(self.tool.a)
        for rel in b_mod:
            expected[rel] = file_hash(self.tool.b / rel)
        for rel in b_del:
            expected.pop(rel)
        self.tool.go_online()
        timing = self._sync()
        return self._finish("6 offline device returns", expected,
                            "a added 100 and edited 10 files, b edited 5 and deleted 5 "
                            "while apart", timing)

    def all(self) -> Iterator[Outcome]:
        """Yield each outcome as soon as its scenario ends, so progress shows live."""
        steps = [self.initial, self.small_edit, self.rename, self.delete, self.conflict,
                 self.offline]
        for step in steps:
            yield step()


def reset_dir(path: Path) -> None:
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True)
