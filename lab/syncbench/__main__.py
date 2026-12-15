"""Run the bench: `uv run python -m syncbench [--quick] [--tools a,b]`.

Writes results/<date>.json and results/<date>.md next to this package.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import logging
import platform
import shutil
from pathlib import Path

from .proxy import CountingProxy, UdpCountingProxy
from .scenarios import Run, reset_dir
from .tools.base import SyncTool
from .tools.rclone_bisync import RcloneBisync
from .tools.syncmax import Syncmax
from .tools.syncthing import Syncthing
from .tools.unison import Unison
from .tree import QUICK_SPEC, DatasetSpec

TOOLS: dict[str, type[SyncTool]] = {
    "syncthing": Syncthing,
    "rclone-bisync": RcloneBisync,
    "unison": Unison,
    "syncmax": Syncmax,
}
LAB = Path(__file__).resolve().parent.parent
log = logging.getLogger("syncbench")


def run_tool(cls: type[SyncTool], spec: DatasetSpec) -> dict:
    work = LAB / ".work" / cls.name
    reset_dir(work)
    tool = cls(work)
    proxy_cls = UdpCountingProxy if cls.transport == "udp" else CountingProxy
    proxy = proxy_cls(tool.backend_port).start()
    try:
        tool.start(proxy.port)
        outcomes: list[dict] = []
        for step in Run(tool, proxy, spec).all():
            log.info(
                "%s | %s | %.1fs | %d bytes (tool counted %s) | converged=%s correct=%s %s",
                cls.name,
                step.scenario,
                step.seconds,
                step.wire_bytes,
                step.tool_bytes,
                step.converged,
                step.correct,
                step.error,
            )
            outcomes.append(step.to_dict())
        result = {
            "tool": cls.name,
            "version": tool.version(),
            "setup": cls.setup_note,
            "outcomes": outcomes,
        }
        if isinstance(proxy, UdpCountingProxy):
            result["proxy_dropped_datagrams"] = proxy.dropped
        return result
    finally:
        tool.stop()
        proxy.stop()


def to_markdown(report: dict) -> str:
    lines = [
        f"# Sync bench results, {report['date']}",
        "",
        f"Machine: {report['machine']}. Dataset: {report['spec']}.",
        "",
    ]
    for result in report["results"]:
        lines += [
            f"## {result['tool']} ({result['version']})",
            "",
            result["setup"],
            "",
            "| Scenario | Seconds | Wire bytes | Converged | Correct | Detail |",
            "|---|---|---|---|---|---|",
        ]
        for o in result["outcomes"]:
            detail = o["detail"] + (f". Error: {o['error']}" if o["error"] else "")
            if o.get("tool_bytes") is not None and o["tool_bytes"] != o["wire_bytes"]:
                detail += f". The tool itself counted {o['tool_bytes']:,} bytes"
            if o.get("lead_seconds"):
                detail += (
                    f". Window opened before the change; {o['lead_seconds']} s of it was "
                    "harness work, during which the tool already ran"
                )
            lines.append(
                f"| {o['scenario']} | {o['seconds']} | {o['wire_bytes']:,} | "
                f"{'yes' if o['converged'] else 'no'} | "
                f"{'yes' if o['correct'] else 'no'} | {detail} |"
            )
        lines.append("")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quick", action="store_true", help="small dataset for a smoke run")
    parser.add_argument("--tools", default=",".join(TOOLS), help="comma-separated tool names")
    parser.add_argument(
        "--label", default="", help="file name suffix, so a one-tool run keeps the day's full run"
    )
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(message)s")

    spec = QUICK_SPEC if args.quick else DatasetSpec()
    names = args.tools.split(",")
    for name in names:  # check every tool first, so a missing one fails before any run
        if shutil.which(TOOLS[name].binary) is None:
            raise SystemExit(f"{TOOLS[name].binary} is not on PATH; install it or add it")
    report = {
        "date": dt.date.today().isoformat(),
        "machine": f"{platform.system()} {platform.release()}, {platform.processor()}",
        "spec": str(spec),
        "results": [],
    }
    out = LAB / "results"
    out.mkdir(exist_ok=True)
    parts = (report["date"], args.label, "quick" if args.quick else "")
    stem = "-".join(part for part in parts if part)
    for name in names:
        report["results"].append(run_tool(TOOLS[name], spec))
        # Write after each tool, so a crash in a later tool keeps earlier results.
        (out / f"{stem}.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
        (out / f"{stem}.md").write_text(to_markdown(report), encoding="utf-8")
        log.info("wrote %s", out / f"{stem}.md")


if __name__ == "__main__":
    main()
