"""Test data for the bench: seeded dataset generation, tree snapshots and edits."""

from __future__ import annotations

import hashlib
import os
import random
from dataclasses import dataclass
from pathlib import Path

MiB = 1024 * 1024

# Files each tool keeps inside the synced folder for its own bookkeeping. They are
# not user data, so tree comparisons skip them.
_METADATA_PREFIXES = (".st", "~syncthing~", ".syncthing.", ".unison", ".rclone", ".syncmax")


@dataclass(frozen=True)
class DatasetSpec:
    small_files: int = 2000
    folders: int = 20
    min_size: int = 1024
    max_size: int = 32 * 1024
    big_file_mib: int = 64
    seed: int = 42


QUICK_SPEC = DatasetSpec(small_files=200, folders=10, big_file_mib=8)


def is_metadata(rel: Path) -> bool:
    return any(part.startswith(_METADATA_PREFIXES) for part in rel.parts)


def write_random(path: Path, size: int, rng: random.Random) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(rng.randbytes(size))


def make_dataset(root: Path, spec: DatasetSpec) -> None:
    """Small files spread over folders plus one big file, the same bytes every run."""
    rng = random.Random(spec.seed)
    for i in range(spec.small_files):
        rel = Path("docs") / f"f{i % spec.folders:02d}" / f"file{i:05d}.dat"
        write_random(root / rel, rng.randint(spec.min_size, spec.max_size), rng)
    write_random(root / "big" / "video.bin", spec.big_file_mib * MiB, rng)


def user_files(root: Path) -> list[Path]:
    """Relative paths of user files under root, sorted, tool metadata excluded."""
    found = []
    for dirpath, _dirs, files in os.walk(root):
        for name in files:
            rel = (Path(dirpath) / name).relative_to(root)
            if not is_metadata(rel):
                found.append(rel)
    return sorted(found)


def file_hash(path: Path) -> str:
    h = hashlib.blake2b(digest_size=16)
    with path.open("rb") as f:
        while chunk := f.read(MiB):
            h.update(chunk)
    return h.hexdigest()


def listing(root: Path) -> dict[str, int]:
    """Cheap view of a tree: path -> size. Used to poll for convergence."""
    return {rel.as_posix(): (root / rel).stat().st_size for rel in user_files(root)}


def snapshot(root: Path) -> dict[str, str]:
    """Exact view of a tree: path -> content hash."""
    return {rel.as_posix(): file_hash(root / rel) for rel in user_files(root)}


def edit_in_place(path: Path, offset: int, data: bytes) -> None:
    with path.open("r+b") as f:
        f.seek(offset)
        f.write(data)


def find_contents(roots: list[Path], wanted: dict[str, int]) -> set[str]:
    """Return which wanted hashes (hash -> size) exist anywhere under roots.

    Used to answer "can a deleted or overwritten file still be recovered?".
    Only files whose size matches a wanted size get hashed.
    """
    sizes = set(wanted.values())
    found: set[str] = set()
    for root in roots:
        for dirpath, _dirs, files in os.walk(root):
            for name in files:
                path = Path(dirpath) / name
                try:
                    if path.stat().st_size in sizes:
                        digest = file_hash(path)
                        if digest in wanted:
                            found.add(digest)
                except OSError:
                    continue  # a tool removed a temp file while we walked
    return found
