import socket
import threading

from syncbench.proxy import CountingProxy, UdpCountingProxy
from syncbench.tree import QUICK_SPEC, find_contents, make_dataset, snapshot


def test_dataset_is_deterministic(tmp_path):
    make_dataset(tmp_path / "one", QUICK_SPEC)
    make_dataset(tmp_path / "two", QUICK_SPEC)
    one, two = snapshot(tmp_path / "one"), snapshot(tmp_path / "two")
    assert one == two
    assert len(one) == QUICK_SPEC.small_files + 1


def test_tool_metadata_is_ignored(tmp_path):
    (tmp_path / ".stfolder").mkdir()
    (tmp_path / ".stfolder" / "marker").write_bytes(b"x")
    (tmp_path / ".syncmax" / "history").mkdir(parents=True)
    (tmp_path / ".syncmax" / "history" / "old.txt").write_bytes(b"z")
    (tmp_path / "real.txt").write_bytes(b"y")
    assert list(snapshot(tmp_path)) == ["real.txt"]


def test_find_contents_spots_renamed_copy(tmp_path):
    (tmp_path / "a.txt").write_bytes(b"hello")
    wanted = {snapshot(tmp_path)["a.txt"]: 5}
    (tmp_path / "a.txt").rename(tmp_path / "moved.bak")
    assert find_contents([tmp_path], wanted) == set(wanted)


def test_proxy_counts_both_directions():
    server = socket.socket()
    server.bind(("127.0.0.1", 0))
    server.listen(1)

    def echo():
        conn, _ = server.accept()
        conn.sendall(conn.recv(100))
        conn.close()

    threading.Thread(target=echo, daemon=True).start()
    proxy = CountingProxy(server.getsockname()[1]).start()
    with socket.create_connection(("127.0.0.1", proxy.port)) as client:
        client.sendall(b"12345")
        assert client.recv(100) == b"12345"
    proxy.stop()
    assert proxy.take() == 10


def test_udp_proxy_counts_both_directions_per_client():
    server = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    server.bind(("127.0.0.1", 0))
    server.settimeout(5)

    def echo():
        for _ in range(4):
            data, addr = server.recvfrom(65536)
            server.sendto(data, addr)

    threading.Thread(target=echo, daemon=True).start()
    proxy = UdpCountingProxy(server.getsockname()[1]).start()
    sizes = [100, 2000, 60000]
    clients = [socket.socket(socket.AF_INET, socket.SOCK_DGRAM) for _ in range(2)]
    for c in clients:
        c.settimeout(5)
    for n in sizes:
        clients[0].sendto(b"x" * n, ("127.0.0.1", proxy.port))
        assert clients[0].recvfrom(65536)[0] == b"x" * n
    clients[1].sendto(b"other", ("127.0.0.1", proxy.port))
    assert clients[1].recvfrom(65536)[0] == b"other"
    proxy.stop()
    for c in clients:
        c.close()
    server.close()
    assert proxy.take() == 2 * (sum(sizes) + 5)
