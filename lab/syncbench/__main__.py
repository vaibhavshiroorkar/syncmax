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

from .proxy import CountingProxy
from .scenarios import Outcome, Run, reset_dir
from .tools.base import SyncTool
from .tools.rclone_bisync import RcloneBisync
from .tools.syncthing import Syncthing
from .tools.unison import Unison
from .tree import QUICK_SPEC, DatasetSpec

TOOLS: dict[str, type[SyncTool]] = {
    "syncthing": Syncthing,
    "rclone-bisync": RcloneBisync,
    "unison": Unison,
}
LAB = Path(__file__).resolve().parent.parent
log = logging.getLogger("syncbench")


def run_tool(cls: type[SyncTool], spec: DatasetSpec) -> dict:
    work = LAB / ".work" / cls.name
    reset_dir(work)
    tool = cls(work)
    proxy = CountingProxy(tool.backend_port).start()
    try:
        tool.start(proxy.port)
        outcomes: list[Outcome] = []
        for step in Run(tool, proxy, spec).all():
            log.info("%s | %s | %.1fs | %d bytes | converged=%s correct=%s %s",
                     cls.name, step.scenario, step.seconds, step.wire_bytes,
                     step.converged, step.correct, step.error)
            outcomes.append(step)
        return {"tool": cls.name, "version": tool.version(), "setup": cls.setup_note,
                "outcomes": [o.to_dict() for o in outcomes]}
    finally:
        tool.stop()
        proxy.stop()


def to_markdown(report: dict) -> str:
    lines = [f"# Sync bench results, {report['date']}", "",
             f"Machine: {report['machine']}. Dataset: {report['spec']}.", ""]
    for result in report["results"]:
        lines += [f"## {result['tool']} ({result['version']})", "", result["setup"], "",
                  "| Scenario | Seconds | Wire bytes | Converged | Correct | Detail |",
                  "|---|---|---|---|---|---|"]
        for o in result["outcomes"]:
            detail = o["detail"] + (f". Error: {o['error']}" if o["error"] else "")
            lines.append(f"| {o['scenario']} | {o['seconds']} | {o['wire_bytes']:,} | "
                         f"{'yes' if o['converged'] else 'no'} | "
                         f"{'yes' if o['correct'] else 'no'} | {detail} |")
        lines.append("")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quick", action="store_true", help="small dataset for a smoke run")
    parser.add_argument("--tools", default=",".join(TOOLS), help="comma-separated tool names")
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
    stem = report["date"] + ("-quick" if args.quick else "")
    for name in names:
        report["results"].append(run_tool(TOOLS[name], spec))
        # Write after each tool, so a crash in a later tool keeps earlier results.
        (out / f"{stem}.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
        (out / f"{stem}.md").write_text(to_markdown(report), encoding="utf-8")
        log.info("wrote %s", out / f"{stem}.md")


if __name__ == "__main__":
    main()
