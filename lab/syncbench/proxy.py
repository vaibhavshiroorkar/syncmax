"""A loopback TCP proxy that counts every byte in both directions.

Each tool's device-to-device or device-to-cloud traffic goes through one of these,
so "bytes on the wire" means the same thing for every tool.
"""

from __future__ import annotations

import selectors
import socket
import threading


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class CountingProxy:
    def __init__(self, target_port: int) -> None:
        self.target_port = target_port
        self._server = socket.socket()
        self._server.bind(("127.0.0.1", 0))
        self._server.listen(64)
        self._server.settimeout(0.5)
        self.port = self._server.getsockname()[1]
        self._bytes = 0
        self._lock = threading.Lock()
        self._stopping = threading.Event()
        self._thread = threading.Thread(target=self._accept_loop, daemon=True)

    def start(self) -> CountingProxy:
        self._thread.start()
        return self

    def stop(self) -> None:
        self._stopping.set()
        self._thread.join(timeout=2)
        self._server.close()

    def take(self) -> int:
        """Return the bytes counted since the last call and reset the counter."""
        with self._lock:
            count, self._bytes = self._bytes, 0
        return count

    def _accept_loop(self) -> None:
        while not self._stopping.is_set():
            try:
                client, _ = self._server.accept()
            except TimeoutError:
                continue
            except OSError:
                return
            try:
                upstream = socket.create_connection(("127.0.0.1", self.target_port))
            except OSError:
                client.close()
                continue
            for src, dst in ((client, upstream), (upstream, client)):
                threading.Thread(target=self._pump, args=(src, dst), daemon=True).start()

    def _pump(self, src: socket.socket, dst: socket.socket) -> None:
        try:
            while chunk := src.recv(256 * 1024):
                with self._lock:
                    self._bytes += len(chunk)
                dst.sendall(chunk)
        except OSError:
            pass  # either side closed; the other pump thread closes its end
        finally:
            for s in (src, dst):
                try:
                    s.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass


class UdpCountingProxy:
    """The UDP twin of CountingProxy, for tools that speak QUIC (Syncmax on iroh).

    Datagrams to `port` go to `target_port` from one upstream socket per
    client address, and replies come back the same way. Every payload byte
    is counted, both directions, as CountingProxy counts TCP payload bytes.
    """

    BUFFER = 8 << 20

    def __init__(self, target_port: int) -> None:
        self.target_port = target_port
        self._front = self._socket()
        self.port = self._front.getsockname()[1]
        self._upstream: dict[tuple[str, int], socket.socket] = {}
        self._client_of: dict[socket.socket, tuple[str, int]] = {}
        self._bytes = 0
        self.dropped = 0
        self._lock = threading.Lock()
        self._stopping = threading.Event()
        self._thread = threading.Thread(target=self._loop, daemon=True)

    def _socket(self) -> socket.socket:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        # Large buffers so bursts are not dropped here instead of in the tool.
        s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, self.BUFFER)
        s.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, self.BUFFER)
        s.bind(("127.0.0.1", 0))
        return s

    def start(self) -> UdpCountingProxy:
        self._thread.start()
        return self

    def stop(self) -> None:
        self._stopping.set()
        self._thread.join(timeout=2)
        for s in [self._front, *self._upstream.values()]:
            s.close()

    def take(self) -> int:
        """Return the bytes counted since the last call and reset the counter."""
        with self._lock:
            count, self._bytes = self._bytes, 0
        return count

    def _loop(self) -> None:
        with selectors.DefaultSelector() as sel:
            sel.register(self._front, selectors.EVENT_READ)
            while not self._stopping.is_set():
                for key, _ in sel.select(timeout=0.2):
                    sock = key.fileobj
                    try:
                        data, addr = sock.recvfrom(65536)
                    except OSError:
                        # Windows reports an ICMP "port unreachable" from an
                        # earlier send as an error on the next receive. The
                        # tool is down for a moment (go_offline); keep going.
                        continue
                    with self._lock:
                        self._bytes += len(data)
                    if sock is self._front:
                        up = self._upstream.get(addr)
                        if up is None:
                            up = self._socket()
                            self._upstream[addr] = up
                            self._client_of[up] = addr
                            sel.register(up, selectors.EVENT_READ)
                        self._send(up, data, ("127.0.0.1", self.target_port))
                    else:
                        self._send(self._front, data, self._client_of[sock])

    def _send(self, sock: socket.socket, data: bytes, to: tuple[str, int]) -> None:
        try:
            sock.sendto(data, to)
        except OSError:
            # UDP: the tool retransmits. Counted so a run can report it.
            self.dropped += 1
