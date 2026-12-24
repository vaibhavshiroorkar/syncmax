"""A failed Rust build must fail the app build.

Cargokit's Windows launcher ended with an `If` that was false, which resets
the exit code to 0. Gradle then packed the Rust library of the last good
build: 0.2.8 shipped with 0.2.7's core and never got past its logo.
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

LAUNCHER = Path(__file__).parents[2] / "app/rust_builder/cargokit/run_build_tool.cmd"


@pytest.mark.skipif(sys.platform != "win32", reason="a Windows batch file")
def test_launcher_passes_a_failure_on(tmp_path: Path) -> None:
    # Any program that fails can stand in for Dart. It must be an .exe: a
    # batch file started without `call` would end the launcher early.
    dart = tmp_path / "flutter/bin/cache/dart-sdk/bin/dart.exe"
    dart.parent.mkdir(parents=True)
    shutil.copy(Path(os.environ["SYSTEMROOT"]) / "System32/where.exe", dart)
    env = os.environ | {
        "FLUTTER_ROOT": str(tmp_path / "flutter"),
        "CARGOKIT_TOOL_TEMP_DIR": str(tmp_path / "tool"),
    }
    assert subprocess.run([dart, "build-gradle"], capture_output=True).returncode != 0

    run = subprocess.run([LAUNCHER, "build-gradle"], env=env, capture_output=True)

    assert run.returncode != 0
