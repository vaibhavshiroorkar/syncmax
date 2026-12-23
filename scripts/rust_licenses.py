"""Collect the licenses of the Rust crates inside the app.

Usage: python scripts/rust_licenses.py [--check]

Flutter's license page lists only Dart and Flutter packages, so the app
also bundles the file this writes. It covers what `syncmax_bridge` links
on Android and Windows; build and test tools are not shipped. With
--check it writes nothing and fails if the file is out of date.
"""

import argparse
import json
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "app" / "assets" / "rust_licenses.json"
TARGETS = ("aarch64-linux-android", "x86_64-pc-windows-msvc")
APP_CRATE = "syncmax_bridge"
NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")


def metadata(target):
    cmd = ["cargo", "metadata", "--locked", "--format-version", "1"]
    out = subprocess.run(
        [*cmd, "--filter-platform", target],
        cwd=ROOT,
        check=True,
        stdout=subprocess.PIPE,
        encoding="utf-8",
    )
    return json.loads(out.stdout)


def shipped(meta):
    """The packages the app crate links, itself and our own left out."""
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo = [i for i, p in packages.items() if p["name"] == APP_CRATE]
    seen = set(todo)
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            linked = any(k["kind"] is None for k in dep["dep_kinds"])
            if linked and dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    return [packages[i] for i in seen if packages[i]["source"]]


def texts(package):
    """The license files at the top of a crate, or its SPDX line."""
    folder = Path(package["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(NAMES)]
    found = []
    for f in sorted(files):
        text = f.read_text(encoding="utf-8", errors="replace")
        found.append("\n".join(line.rstrip() for line in text.splitlines()).strip())
    spdx = package["license"] or "see " + str(package["repository"])
    return found or [f"License: {spdx} (the crate has no license file)"]


def collect():
    crates = {}
    for target in TARGETS:
        for p in shipped(metadata(target)):
            crates[p["name"], p["version"]] = p
    by_text = defaultdict(set)
    for (name, _), p in crates.items():
        for text in texts(p):
            by_text[text].add(name)
    entries = [{"packages": sorted(names), "text": text} for text, names in by_text.items()]
    entries.sort(key=lambda e: (e["packages"], e["text"]))
    return len(crates), json.dumps(entries, ensure_ascii=False, indent=0) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true")
    check = parser.parse_args().check
    count, new = collect()
    if check:
        if not OUT.exists() or OUT.read_text(encoding="utf-8") != new:
            sys.exit(f"{OUT.name} is out of date: run python scripts/rust_licenses.py")
        print(f"{OUT.name} covers all {count} crates")
        return
    OUT.write_text(new, encoding="utf-8", newline="\n")
    print(f"wrote {OUT.name}: {count} crates, {len(new.encode()):,} bytes")


if __name__ == "__main__":
    main()
