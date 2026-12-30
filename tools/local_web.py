"""Cooperative handover between local Console checkouts on the same account."""
from __future__ import annotations

from contextlib import contextmanager
import errno
import fcntl
from http.server import ThreadingHTTPServer
from pathlib import Path
import time

WEB_PORT = 7316


def local_request(request) -> bool:
    """Allow a person to follow a link to the UI. Data reads and actions stay local."""
    bound_host, port = request.server.server_address[:2]
    h = request.headers
    host = h.get("Host", "")
    # 服务器显式绑定到非回环地址（LAN 演示口径）时，接受该绑定地址本身作为
    # Host——不放宽到任意 Host，Origin 仍须同源或缺失。
    admitted = (f"127.0.0.1:{port}", f"localhost:{port}")
    if bound_host not in ("", "0.0.0.0", "127.0.0.1", "localhost"):
        admitted += (f"{bound_host}:{port}",)
    if (len(h.get_all("Host", [])) != 1 or host not in admitted
            or h.get_all("Origin", []) not in ([], ["http://" + host])):
        return False
    site = h.get_all("Sec-Fetch-Site", [])
    if site in ([], ["none"], ["same-origin"]):
        return True
    return (request.command == "GET" and request.path in ("/", "/index.html")
            and "Origin" not in h and site in (["cross-site"], ["same-site"])
            and h.get_all("Sec-Fetch-Dest", []) == ["document"]
            and h.get_all("Sec-Fetch-Mode", []) == ["navigate"]
            and h.get_all("Sec-Fetch-User", []) == ["?1"])


def _acquire(file, mode):
    try:
        fcntl.flock(file, mode | fcntl.LOCK_NB)
        return True
    except BlockingIOError:
        return False


@contextmanager
def _handover(port):
    # The incoming process holds "start" while waiting for "serving". The
    # incumbent observes that lock and drains its own requests before leaving.
    # A crash releases both locks. No PID file, signal or HTTP shutdown route.
    directory = Path.home() / ".local" / "state" / "tachy-console"
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (directory / f"{port}.start").open("ab") as start, (
        directory / f"{port}.serving"
    ).open("ab") as serving:
        # Allow for an in-flight 120 s local model call.
        deadline = time.monotonic() + 135
        for lock in (start, serving):
            while not _acquire(lock, fcntl.LOCK_EX):
                if time.monotonic() >= deadline:
                    raise SystemExit(f"等待 Console Web 在 {port} 完成请求超时。请检查本机日志。")
                time.sleep(0.05)
        yield start


class _LocalWeb(ThreadingHTTPServer):
    daemon_threads = False  # server_close waits for handlers, including SQLite writes.
    timeout = 0.2

    def get_request(self):
        connection, address = super().get_request()
        # Bound idle browser preconnects without shortening model call timeouts.
        connection.settimeout(5)
        return connection, address


def serve(address, handler):
    host, port = address
    with _handover(port) as start:
        try:
            server = _LocalWeb(address, handler)
        except OSError as error:
            if error.errno == errno.EADDRINUSE:
                raise SystemExit(f"{port} 已被其他进程占用。请核实并关闭占用者后重试，未更换端口。") from None
            raise
        with server:
            fcntl.flock(start, fcntl.LOCK_UN)
            mode = getattr(handler, "console_mode", "management")
            print(f"Tachy Console {mode} listening on http://{host}:{port}/", flush=True)
            while _acquire(start, fcntl.LOCK_SH):
                fcntl.flock(start, fcntl.LOCK_UN)
                server.handle_request()


def stop():
    with _handover(WEB_PORT):
        print(f"当前用户在 {WEB_PORT} 的 Console Web 已退出或未运行。")
