"""Exercise Web replacement on private loopback sockets, never the operator's port."""
import http.client
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import tempfile
import unittest

if __package__:
    from .test_factory_http import private_server
else:
    from test_factory_http import private_server


WORKER = """
from http.server import BaseHTTPRequestHandler
from pathlib import Path
import sys
sys.path.insert(0, '.')
import local_web
local_web.WEB_PORT = int(sys.argv[1])
assert local_web.WEB_PORT >= 50000 and Path.home() == Path(sys.argv[2])
if sys.argv[3] == 'stop':
    local_web.stop()
    sys.exit(0)
if sys.argv[3] in ('console.py', 'demo_server.py'):
    import runpy
    sys.argv = sys.argv[3:]
    runpy.run_path(sys.argv[0], run_name='__main__')
    sys.exit(0)

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == '/pending':
            print('pending', flush=True)
            assert sys.stdin.readline().strip() == 'finish'
        self.send_response(200)
        self.end_headers()
        self.wfile.write(sys.argv[3].encode())

local_web.serve(('127.0.0.1', local_web.WEB_PORT), Handler)
"""


class LocalWebTest(unittest.TestCase):
    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.home = home.name
        self.reserved = private_server()
        self.addCleanup(self.reserved.server_close)
        self.port = self.reserved.server_port

    def worker(self, version, *args):
        child = subprocess.Popen(
            [sys.executable, "-IBc", WORKER, str(self.port), self.home, version, *args],
            cwd=Path(__file__).resolve().parent,
            env={**os.environ, "HOME": self.home, "TACHY_FACTORY_LAB_DB": self.home + "/stale",
                 "TACHY_NODE_REGISTRY": self.home + "/nodes.json"},
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        )

        def close():
            if child.poll() is None:
                child.terminate()
            child.communicate(timeout=8)

        self.addCleanup(close)
        return child

    def line(self, child):
        self.assertTrue(select.select([child.stdout], [], [], 8)[0], "server did not respond")
        return child.stdout.readline().strip()

    def ready(self, child):
        self.assertIn(f"http://127.0.0.1:{self.port}/", self.line(child))

    def request(self, path="/"):
        client = http.client.HTTPConnection("127.0.0.1", self.port, timeout=8)
        self.addCleanup(client.close)
        client.request("GET", path)
        return client

    def test_handover_finishes_in_flight_request_and_reuses_address(self):
        self.reserved.server_close()
        old = self.worker("old")
        self.ready(old)
        pending = self.request("/pending")
        self.assertEqual(self.line(old), "pending")
        new = self.worker("new")
        self.assertFalse(select.select([new.stdout], [], [], 0.45)[0])
        old.stdin.write("finish\n")
        old.stdin.flush()
        self.assertEqual(pending.getresponse().read(), b"old")
        self.ready(new)
        self.assertEqual(old.wait(timeout=8), 0)
        self.assertEqual(self.request().getresponse().read(), b"new")
        self.assertEqual(self.worker("stop").wait(timeout=8), 0)
        self.assertEqual(new.wait(timeout=8), 0)
        self.assertEqual(self.worker("stop").wait(timeout=8), 0)

    def test_foreign_listener_is_untouched(self):
        new = self.worker("new")
        self.assertIn("其他进程占用", self.line(new))
        self.assertNotEqual(new.wait(timeout=8), 0)
        self.assertEqual(self.worker("stop").wait(timeout=8), 0)
        with socket.create_connection(self.reserved.server_address, timeout=3):
            pass

    def test_abnormal_exit_does_not_block_next_version(self):
        self.reserved.server_close()
        old = self.worker("old")
        self.ready(old)
        old.terminate()
        old.wait(timeout=8)
        new = self.worker("new")
        self.ready(new)
        self.assertEqual(self.request().getresponse().read(), b"new")

    def test_operator_scripts_reject_stale_port_override_before_startup(self):
        tools = Path(__file__).resolve().parent
        for name in ("start_factory_lab.sh", "start_demo.sh", "start_local_stack.sh"):
            result = subprocess.run(
                ["bash", str(tools / name)], capture_output=True, text=True, timeout=5,
                env={"HOME": self.home, "TACHY_DEMO_PORT": "17625", "PATH": "/usr/bin:/bin"},
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("7316", result.stderr)

    def test_demo_scripts_require_database_even_with_old_environment(self):
        tools = Path(__file__).resolve().parent
        for name in ("start_factory_lab.sh", "start_demo.sh"):
            for args in ([], ["--demo-db"], ["--demo-db", ""], ["--demo-db", "a", "--demo-db", "b"]):
                with self.subTest(name=name, args=args):
                    result = subprocess.run(
                        ["bash", str(tools / name), *args], capture_output=True, text=True, timeout=5,
                        env={"HOME": self.home, "TACHY_FACTORY_LAB_DB": self.home + "/old",
                             "PATH": "/usr/bin:/bin"},
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("--demo-db", result.stderr)
        self.assertFalse((Path(self.home) / "old").exists())

    def test_real_entry_points_validate_before_replacing_the_other_mode(self):
        self.reserved.server_close()

        def mode(expected):
            response = self.request("/api/mode").getresponse()
            self.assertEqual(response.status, 200)
            self.assertEqual(json.loads(response.read()), {"mode": expected})
            session = response.getheader("X-Console-Session")
            self.assertRegex(session, r"^[a-f0-9]{16}$")
            return session

        managed = self.worker("demo_server.py")
        self.ready(managed)
        initial = mode("management")
        for endpoint in ("/app.js", "/api/runs", "/api/lab/snapshot?scope=platform"):
            self.assertEqual(self.request(endpoint).getresponse().status, 404)
        invalid = Path(self.home) / "foreign"
        invalid.write_text("foreign file")
        for args in (("--demo-db", str(invalid)), ("--cluster", str(invalid))):
            self.assertNotEqual(self.worker("console.py", *args).wait(timeout=8), 0)
            self.assertEqual(mode("management"), initial)
        self.assertEqual(invalid.read_text(), "foreign file")
        db = Path(self.home) / "admitted"
        demo = self.worker("console.py", "--demo-db", str(db))
        self.ready(demo)
        self.assertEqual(managed.wait(timeout=8), 0)
        session = mode("demo")
        self.assertNotEqual(session, initial)
        for endpoint in ("/management/app.js", "/api/management/snapshot"):
            self.assertEqual(self.request(endpoint).getresponse().status, 404)
        self.assertNotEqual(self.worker("console.py", "--demo-db", str(invalid)).wait(timeout=8), 0)
        self.assertEqual(mode("demo"), session)
        self.assertTrue(db.is_file())
        previous = db.read_bytes()
        managed = self.worker("console.py")
        self.ready(managed)
        self.assertEqual(demo.wait(timeout=8), 0)
        self.assertNotIn(mode("management"), (initial, session))
        self.assertEqual(self.worker("demo_server.py", "--stop").wait(timeout=8), 0)
        self.assertEqual(managed.wait(timeout=8), 0)
        self.assertEqual(db.read_bytes(), previous)
        self.assertFalse((Path(self.home) / "stale").exists())
        self.assertFalse((Path(self.home) / "nodes.json").exists())
