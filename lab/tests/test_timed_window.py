"""The timed window. A live tool syncs on its own as soon as a file changes,
often while the harness is still hashing the expected tree; that traffic must
count. A tool that syncs only when told keeps its window at the sync call."""

import pytest

from syncbench.scenarios import Run
from syncbench.tools.base import SyncTool
from syncbench.tree import QUICK_SPEC


class FakeProxy:
    def __init__(self) -> None:
        self.bytes = 0

    def take(self) -> int:
        n, self.bytes = self.bytes, 0
        return n


class FakeTool(SyncTool):
    name = binary = setup_note = "fake"

    def __init__(self, work, live: bool) -> None:
        super().__init__(work)
        self.live = live
        self.counter = 0

    @property
    def backend_port(self) -> int:
        return 0

    def start(self, proxy_port: int) -> None: ...

    def sync(self) -> None: ...

    def stop(self) -> None: ...

    def version(self) -> str:
        return "fake"

    def counted_bytes(self) -> int:
        return self.counter


@pytest.mark.parametrize(("live", "seen"), [(True, 100), (False, 0)])
def test_traffic_between_change_and_sync_call_counts_only_for_live_tools(tmp_path, live, seen):
    tool, proxy = FakeTool(tmp_path, live), FakeProxy()
    run = Run(tool, proxy, QUICK_SPEC)
    window = run._open()
    proxy.bytes += 100  # the tool synced while the harness hashed
    tool.counter += 100
    timing = run._sync(window)
    assert (timing.wire, timing.counted) == (seen, seen)
