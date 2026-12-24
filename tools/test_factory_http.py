"""Exercise the real demo HTTP handler with a private database and no upstream services.

Run with python3 -IB tools/test_factory_http.py. Set TACHY_FACTORY_LAB_BIN to
include Rust integration tests when the default release binary is unavailable.
"""
from __future__ import annotations

import errno
import http.client
import io
import json
import os
import random
import sqlite3
import sys
import tempfile
import threading
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path
from unittest.mock import patch

# Isolated Python omits the script directory. Suppress the demo's optional
# machine-memory probe, including on a Mac running only the fixture suite.
with patch.object(sys, "path", [str(Path(__file__).resolve().parent), *sys.path]), \
        patch("subprocess.check_output", return_value=b"0"):
    import demo_server as demo
    from test_factory_lab import fixture

gateway = demo.factory_gateway
RELEASE = gateway.RUST_BIN
LAB = "/api/lab/"
SNAPSHOT = LAB + "snapshot?scope="
TRIAL = {"scope": "platform", "case": "ready", "queue_ms": 80, "visible_ms": [30, 40, 60, 100]}
PREVIEW = {"scope": "platform", "revision": 1, "action": "fail", "target": "N1"}
DEMO_API = {"mode": "demo", "ok": True, "service": "tachy-console", "port": 7311, "control_only": True}


def wire(value):
    return io.BytesIO(json.dumps(value).encode())


def fixed_projection(value):
    if "case" in value:
        ready = value["case"] == "ready"
        return {"reason": value["case"], "allowed": ready,
                "prefix_tokens": 45 if ready else 0, "required_tokens": 45,
                "complete_shards": 4 if ready else 0, "data_ready_ms": 100 if ready else None,
                "start_ms": 100 if ready else None, "blocked_ms": 20 if ready else None}
    return fixture(value)


def private_server(handler=demo.BaseHTTPRequestHandler):
    for port in random.sample(range(50000, 65536), 64):
        if "4" in str(port):
            continue
        try:
            return demo.ThreadingHTTPServer(("127.0.0.1", port), handler)
        except OSError as exc:
            if exc.errno != errno.EADDRINUSE:
                raise
    raise RuntimeError("no private Console test port")


class GatewayCase(unittest.TestCase):
    real = False

    def setUp(self):
        stack = ExitStack()
        self.addCleanup(stack.close)
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        self.database = root / "test.sqlite3"
        self.logs = stack.enter_context(patch.object(demo, "print", create=True))
        self.upstream = stack.enter_context(patch.object(
            demo, "_local_open", side_effect=AssertionError("unexpected upstream request")))
        if not self.real:
            # Satisfy the presence check without executing any program.
            stack.enter_context(patch.object(gateway, "RUST_BIN", Path(sys.executable)))
            self.project = stack.enter_context(patch.object(gateway, "project", side_effect=fixed_projection))
            stack.enter_context(patch("subprocess.run", side_effect=AssertionError("unexpected process")))
        self.start()
        self.addCleanup(self.stop)

    def start(self):
        self.handler = demo.make_handler(self.database)
        self.session = self.handler.session
        self.pristine = self.database.read_bytes()
        self.server = private_server(self.handler)
        self.server.daemon_threads = False
        self.host = f"127.0.0.1:{self.server.server_port}"
        self.thread = threading.Thread(target=self.server.serve_forever, args=(0.01,), daemon=True)
        self.thread.start()

    def stop(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2)
        self.assertFalse(self.thread.is_alive())

    def restart(self):
        self.stop()
        self.start()

    def exchange(self, method, path, body=None, headers=None):
        raw = json.dumps(body).encode() if isinstance(body, dict) else body
        fields = {"Host": self.host, "Origin": "http://" + self.host, "Sec-Fetch-Site": "same-origin"}
        if path.startswith("/api/") and path != "/api/mode":
            fields["X-Console-Session"] = self.session.session_id
        if raw is not None:
            fields["Content-Type"] = "application/json; charset=utf-8"
        fields.update(headers or {})
        fields = {k: v for k, v in fields.items() if v is not None}
        client = http.client.HTTPConnection("127.0.0.1", self.server.server_port, timeout=8)
        try:
            client.request(method, path, body=raw, headers=fields)
            response = client.getresponse()
            payload = response.read()
            self.assertEqual(response.getheader("Referrer-Policy"), "no-referrer")
            self.assertEqual(response.getheader("X-Content-Type-Options"), "nosniff")
            self.assertIsNone(response.getheader("Access-Control-Allow-Origin"))
            return response.status, response.headers, payload
        finally:
            client.close()

    def api(self, method, path, body=None, status=200, headers=None):
        code, meta, payload = self.exchange(method, path, body, headers)
        self.assertEqual(code, status, f"{method} {path}")
        self.assertEqual(meta.get_content_type(), "application/json")
        self.assertEqual(meta.get("Cache-Control"), "no-store")
        self.assertEqual(int(meta["Content-Length"]), len(payload))
        result = json.loads(payload)
        self.assertIs(result.get("ok"), status == 200)
        if status == 200 and path.startswith(LAB):
            self.assertIs(result["synthetic"], True)
            self.assertIs(result["execution_allowed"], False)
            self.assertIs(result["resource_lease"], False)
            self.assertEqual(result["source"], "tachy.factory.lab.v1")
        return result

    def preview(self, **changes):
        return self.api("POST", LAB + "preview", {**PREVIEW, **changes})["preview"]

    def command(self, preview, key):
        return {"scope": "platform", "preview_id": preview["id"], "idempotency_key": key}

    def receipt(self, key, status=200):
        return self.api("GET", LAB + "receipt?scope=platform&idempotency_key=" + key, status=status)


class StatelessGatewayCase(GatewayCase):
    """Opening a demo admits its file. A token report must never reopen it."""

    def setUp(self):
        super().setUp()
        self.connection = self.enterContext(patch(
            "sqlite3.connect", side_effect=AssertionError("unexpected journal access")))

    def tearDown(self):
        self.connection.assert_not_called()
        self.assertEqual(self.database.read_bytes(), self.pristine)
        self.assertIsNone(self.session.gateway._LAB)
        self.upstream.assert_not_called()


class LocalHTTP(GatewayCase):
    def test_demo_overview_only_reads_local_model_and_matching_demo_api(self):
        local = ["http://127.0.0.1:7311/healthz", "http://127.0.0.1:11434/api/tags"]
        for mode in ("management", "demo"):
            with self.subTest(mode=mode):
                reference = {"ok": True, "meta": {"authority": "reference-only"}, "cluster_id": "example"}
                self.upstream.reset_mock()
                self.upstream.side_effect = [wire({**DEMO_API, "mode": mode}), wire({"models": []}), wire(reference)]
                value = self.api("GET", "/api/overview")
                expected = local + (["http://127.0.0.1:7311/v1/cluster"] if mode == "demo" else [])
                self.assertEqual([call.args[0] for call in self.upstream.call_args_list], expected)
                self.assertIn("本机演示投影", value["notice"])
                self.assertEqual(value["warp_capabilities"], {})
                self.assertEqual(value["providers"], [])
                self.assertEqual(value["cluster"]["ok"], mode == "demo")
                for key in ("loom", "warp", "infer"):
                    self.assertEqual(value["checks"][key]["state"], "not_probed")
                    self.assertEqual(next(s["state"] for s in value["services"] if s["id"] == key), "not_probed")
        self.upstream.side_effect = [wire(DEMO_API), wire({"models": []}), wire({"ok": True, "real": "private"})]
        self.assertNotIn("private", str(self.api("GET", "/api/overview")))

    def test_demo_session_isolates_enrollments_receipts_and_pending_actions(self):
        def session():
            code, headers, payload = self.exchange("GET", "/api/mode")
            self.assertEqual((code, json.loads(payload)), (200, {"mode": "demo"}))
            self.assertEqual(headers["Cache-Control"], "no-store")
            self.assertRegex(headers["X-Console-Session"], r"^[a-f0-9]{16}$")
            return {"X-Console-Session": headers["X-Console-Session"]}

        first = session()
        self.assertEqual(session(), first)
        for page in ("/", "/index.html"):
            code, _, content = self.exchange("GET", page)
            self.assertEqual(code, 200)
            self.assertIn(first["X-Console-Session"].encode("ascii"), content)
            self.assertNotIn(b"DEMO_SESSION_KEY", content)
        for route in ("/management/index.html", "/management/app.js", "/management/style.css",
                      "/api/cluster", "/api/management", "/api/management/snapshot"):
            self.assertEqual(self.exchange("GET", route)[0], 404)
        self.assertEqual(self.exchange("POST", "/api/management/validate", {})[0], 404)
        old = self.database
        registration = {"cluster_id": "local", "node_id": "spark", "nonce": "a-secret-nonce-1234",
                        "bootstrap_token": "tachy-bootstrap-unused-12345",
                        "capabilities": {"hostname": "first-demo"}}
        legacy = old.parent / "registry.json"
        legacy.write_text('{"nodes":{"other":{}}}')
        with patch.dict(os.environ, TACHY_NODE_REGISTRY=str(legacy), TACHY_FACTORY_LAB_DB=str(old)):
            self.api("POST", "/api/node/enrollment/register", registration, headers=first)
            self.assertEqual(legacy.read_text(), '{"nodes":{"other":{}}}')
            self.assertEqual(list(self.session.store.nodes()), ["spark"])
            self.assertNotIn(registration["nonce"].encode(), old.read_bytes())
            self.assertNotIn(registration["bootstrap_token"].encode(), old.read_bytes())
            receipt = self.api("POST", LAB + "apply", self.command(self.preview(), "first"), headers=first)
            pending = self.preview(action="recover", revision=2)
            self.session.events.appendleft({"id": "first-browser"})
            self.database = old.with_name("second")
            self.restart()
            self.assertNotEqual(session(), first)
            self.assertEqual(self.api("GET", "/api/runs")["runs"], [])
            self.assertEqual(self.session.store.nodes(), {})
            self.assertEqual(self.api("GET", LAB + "proposals?scope=platform")["proposals"], [])
            self.assertEqual(self.receipt("first", 404)["error"], "receipt_unknown")
            for method, route, body in (("GET", "/api/runs", None), ("POST", LAB + "preview", PREVIEW),
                                        ("POST", "/api/node/enrollment/register", registration),
                                        ("POST", "/api/generate", {})):
                error = self.api(method, route, body, 409, first)
                self.assertEqual(error["error"], "session_changed")
            self.assertEqual(self.database.read_bytes(), self.pristine)
            self.database = old
            self.restart()
            self.assertNotEqual(session(), first)
            self.assertEqual(self.session.store.nodes()["spark"]["summary"]["hostname"], "first-demo")
            self.assertEqual(self.receipt("first")["receipt"], receipt["receipt"])
            self.assertEqual(self.api("GET", LAB + "proposals?scope=platform")["proposals"], [pending])
            self.assertEqual(self.api("GET", "/api/runs")["runs"], [])
        self.upstream.assert_not_called()

    def test_console_assets_and_lab_verb_routing(self):
        code, meta, raw = self.exchange("GET", "/")
        self.assertEqual((code, meta.get_content_type()), (200, "text/html"))
        code, head, empty = self.exchange("HEAD", "/")
        self.assertEqual((code, int(head["Content-Length"]), empty), (200, len(raw), b""))
        code, meta, _ = self.exchange("GET", "/app.js")
        self.assertEqual((code, meta.get_content_type()), (200, "text/javascript"))
        self.assertEqual(self.exchange("GET", "/not-an-asset")[0], 404)
        self.api("GET", LAB + "apply?scope=platform", status=404)
        self.api("POST", LAB + "snapshot", {"scope": "platform"}, 404)
        self.api("POST", LAB + "execute", {"scope": "platform"}, 404)
        self.project.assert_not_called()

    def test_only_matching_loopback_origins_reach_the_adapter(self):
        for headers in (
            {"Host": "console.invalid"}, {"Origin": "https://console.invalid"},
            {"Origin": "null"}, {"Origin": "http://127.0.0.1:7311"}, {"Sec-Fetch-Site": "cross-site"},
        ):
            with self.subTest(headers=headers):
                for method, path, body in (("GET", SNAPSHOT + "platform", None), ("POST", LAB + "preview", PREVIEW)):
                    error = self.api(method, path, body, 403, headers)
                    self.assertEqual(error["error"], "loopback_only")
        self.project.assert_not_called()
        self.assertEqual(self.database.read_bytes(), self.pristine)
        alias = f"localhost:{self.server.server_port}"
        self.api("GET", SNAPSHOT + "platform", headers={"Host": alias, "Origin": "http://" + alias})
        self.api("GET", SNAPSHOT + "alpha", headers={"Origin": None, "Sec-Fetch-Site": None})

    def test_old_browser_cannot_use_an_unpinned_request_as_a_cli(self):
        old = self.session.session_id
        self.database = self.database.with_name("second")
        self.restart()
        self.assertNotEqual(self.session.session_id, old)
        bare = {"Origin": None, "Sec-Fetch-Site": None, "X-Console-Session": None}
        for headers in ({"Origin": "http://" + self.host}, {"Sec-Fetch-Site": "same-origin"},
                        {"Sec-Fetch-Mode": "cors"}, {"Sec-Fetch-Dest": "empty"},
                        {"X-Console-Session": old}):
            for method, path, body in (("GET", SNAPSHOT + "platform", None),
                                       ("POST", LAB + "preview", PREVIEW),
                                       ("POST", LAB + "apply", {}),
                                       ("POST", "/api/node/enrollment/register", {}),
                                       ("POST", "/api/generate", {})):
                with self.subTest(headers=headers, route=path):
                    result = self.api(method, path, body, 409, {**bare, **headers})
                    self.assertEqual(result["error"], "session_changed")
        self.project.assert_not_called()
        self.upstream.assert_not_called()
        self.assertEqual(self.database.read_bytes(), self.pristine)
        # Existing CLI clients omit both browser metadata and the session header.
        self.api("GET", SNAPSHOT + "platform", headers=bare)
        self.api("POST", LAB + "preview", PREVIEW, headers=bare)
        self.api("POST", LAB + "preview", PREVIEW)

    def test_invalid_json_and_wrong_media_type_never_create_a_preview(self):
        for body, headers in (
            (PREVIEW, {"Content-Type": "text/plain"}), (b"", {}), (b"[]", {}), (b"{", {}),
            (b'{"scope":"platform","scope":"alpha"}', {}), (b'{"revision":NaN}', {}),
            (b'{"note":"' + b"x" * demo.MAX_BODY + b'"}', {}),
        ):
            with self.subTest(body=body):
                self.api("POST", LAB + "preview", body, 400, headers)
        self.project.assert_not_called()
        self.assertEqual(self.database.read_bytes(), self.pristine)

    def test_named_parameters_are_closed_and_scope_is_explicit(self):
        for suffix in ("snapshot", "snapshot?scope=other", "snapshot?scope=alpha&scope=platform",
                       "snapshot?scope=alpha&project=alpha-two", "receipt?scope=platform"):
            self.api("GET", LAB + suffix, status=400)
        for field, value in (("revision", True), ("revision", 1.5), ("execution_allowed", True),
                             ("target", "N9"), ("action", "execute")):
            self.api("POST", LAB + "preview", {**PREVIEW, field: value}, 400)
        self.api("POST", LAB + "preview?scope=platform", PREVIEW, 400)
        self.api("POST", LAB + "apply", {"scope": "platform", "preview_id": "unknown"}, 400)
        self.assertEqual(self.api("GET", LAB + "proposals?scope=platform")["proposals"], [])

    def test_read_only_views_cannot_receive_operations_or_other_projects(self):
        p = self.preview()
        cmd = self.command(p, "scope-test")
        self.api("POST", LAB + "apply", cmd)
        for scope, ids in (
            ("alpha", ["R001", "R002", "R005"]), ("alpha-one", ["R001", "R005"]),
            ("alpha-two", ["R002"]), ("beta", ["R003", "R004", "R006"]),
        ):
            v = self.api("GET", SNAPSHOT + scope)
            self.assertEqual((v["scope"], v["revision"], v["events"]), (scope, 2, []))
            self.assertEqual([r["id"] for r in v["runs"]], ids)
            self.assertFalse(v.keys() & {"layout", "nodes", "groups", "online_gpus", "pending_gpus", "ready_groups"})
            self.assertFalse(any(r.keys() & {"group", "original_group", "internal", "attempt_log"} for r in v["runs"]))
            self.api("GET", LAB + "proposals?scope=" + scope, status=403)
            self.api("GET", LAB + f"receipt?scope={scope}&idempotency_key=scope-test", status=403)
            for action, body in (("preview", PREVIEW), ("apply", cmd), ("simulate", TRIAL),
                                 ("dismiss", {"preview_id": p["id"]})):
                error = self.api("POST", LAB + action, {**body, "scope": scope}, 403)
                self.assertEqual(error["error"], "read_only")

    def test_original_receipt_survives_restart_without_duplicate_events(self):
        key = "http-test-original"
        p, sibling = self.preview(), self.preview(target="N5")
        cmd = self.command(p, key)
        self.assertEqual(self.receipt(key, 404)["error"], "receipt_unknown")
        self.assertEqual(self.api("GET", SNAPSHOT + "platform")["revision"], 1)
        first = self.api("POST", LAB + "apply", cmd)
        self.assertFalse(first["replayed"])
        self.restart()
        old = self.receipt(key)
        self.assertEqual(old, {**first, "replayed": True})
        self.assertEqual(self.api("POST", LAB + "apply", cmd), old)
        self.assertEqual(self.api("GET", SNAPSHOT + "platform")["events"], [old["receipt"]])
        for payload, reason in ((self.command(sibling, key), "key_conflict"),
                                (self.command(sibling, "new"), "stale_revision"),
                                (self.command(p, "another"), "already_applied")):
            self.assertEqual(self.api("POST", LAB + "apply", payload, 409)["error"], reason)
        self.assertNotIn(key, str(self.logs.call_args_list))

    def test_dismiss_resolves_an_unconfirmed_request_without_undoing_a_commit(self):
        p = self.preview()
        cmd = self.command(p, "unconfirmed")
        self.receipt("unconfirmed", 404)
        proposals = self.api("GET", LAB + "proposals?scope=platform")
        self.assertEqual(proposals["proposals"], [p])
        dismissal = {"scope": "platform", "preview_id": p["id"]}
        self.assertTrue(self.api("POST", LAB + "dismiss", dismissal)["dismissed"])
        self.assertEqual(self.api("POST", LAB + "apply", cmd, 409)["error"], "preview_dismissed")
        second = self.preview()
        self.api("POST", LAB + "apply", self.command(second, "committed"))
        dismissal["preview_id"] = second["id"]
        self.assertEqual(self.api("POST", LAB + "dismiss", dismissal, 409)["error"], "already_applied")
        self.assertEqual(self.receipt("committed")["revision"], 2)

    def test_receipt_miss_during_an_inflight_commit_cannot_undo_it(self):
        p = self.preview()
        entered, resume = threading.Event(), threading.Event()

        def paused(value):
            entered.set()
            if not resume.wait(5):
                raise TimeoutError("test did not resume")
            return fixed_projection(value)

        self.project.side_effect = paused
        with ThreadPoolExecutor(max_workers=2) as pool:
            apply = pool.submit(self.api, "POST", LAB + "apply", self.command(p, "inflight"))
            try:
                self.assertTrue(entered.wait(2))
                self.assertEqual(self.receipt("inflight", 404)["error"], "receipt_unknown")
                dismiss = pool.submit(self.api, "POST", LAB + "dismiss",
                                      {"scope": "platform", "preview_id": p["id"]}, 409)
            finally:
                resume.set()
            self.assertEqual(apply.result()["revision"], 2)
            self.assertEqual(dismiss.result()["error"], "already_applied")
        self.assertEqual(self.receipt("inflight")["receipt"]["preview_id"], p["id"])

    def test_simulation_validates_the_window_and_does_not_modify_the_journal(self):
        for changes in ({"queue_ms": True}, {"queue_ms": -1}, {"queue_ms": 60001},
                        {"visible_ms": [10, 20, 30]}, {"visible_ms": [10, 20, 30, 1.5]},
                        {"case": "unknown"}, {"extra": True},
                        {"case": "cancelled", "visible_ms": [30, 40, 60, 90]}):
            error = self.api("POST", LAB + "simulate", {**TRIAL, **changes}, 400)
            self.assertEqual(error["error"], "invalid_window")
        self.project.assert_not_called()
        outcome = self.api("POST", LAB + "simulate", TRIAL)
        self.assertEqual(outcome["scope"], "platform")
        self.assertEqual((outcome["result"]["start_ms"], outcome["result"]["blocked_ms"]), (100, 20))
        self.project.assert_called_once_with(outcome["input"])
        self.assertNotIn("scope", outcome["input"])
        self.assertEqual(self.database.read_bytes(), self.pristine)

    def test_missing_and_unavailable_projectors_are_explicit(self):
        with patch.object(gateway, "RUST_BIN", self.database.parent / "absent"):
            self.assertEqual(self.api("GET", SNAPSHOT + "alpha", status=503)["error"], "lab_missing")
        self.project.side_effect = ValueError("private adapter diagnostic")
        for method, path, body in (("POST", LAB + "simulate", TRIAL), ("GET", SNAPSHOT + "platform", None)):
            error = self.api(method, path, body, 503)
            self.assertNotIn("private adapter diagnostic", str(error))
        self.project.side_effect = None
        for change in ({"reason": "stale"}, {"allowed": 1}, {"allowed": False}, {"start_ms": -1},
                       {"data_ready_ms": None}, {"start_ms": 60_001}, {"prefix_tokens": 44},
                       {"required_tokens": 0}, {"complete_shards": 5}, {"resource_lease": True}):
            with self.subTest(change=change):
                self.project.return_value = {**fixed_projection(TRIAL), **change}
                self.api("POST", LAB + "simulate", TRIAL, 503)

    def test_receipt_lookup_does_not_execute_work_and_reports_storage_errors(self):
        cmd = self.command(self.preview(), "reconcile")
        first = self.api("POST", LAB + "apply", cmd)
        self.restart()
        self.project.reset_mock()
        self.project.side_effect = ValueError("projection unavailable")
        self.assertEqual(self.receipt("reconcile")["receipt"], first["receipt"])
        self.assertTrue(self.api("POST", LAB + "apply", cmd)["replayed"])
        self.project.assert_not_called()
        self.restart()
        self.database.rename(self.database.with_suffix(".old"))
        self.assertEqual(self.receipt("reconcile", 503)["error"], "lab_unavailable")
        self.assertFalse(self.database.exists())

    def test_offline_inspection_never_seeds_a_database_or_returns_a_false_receipt(self):
        with patch.object(gateway, "RUST_BIN", self.database.parent / "absent"):
            self.database.rename(self.database.with_suffix(".old"))
            self.receipt("unknown", 503)
            self.api("GET", LAB + "events?scope=platform", status=503)
            self.api("POST", LAB + "dismiss", {"scope": "platform", "preview_id": "a" * 32}, 503)
            self.assertFalse(self.database.exists())
            self.database.touch()
            self.receipt("unknown", 503)
            self.api("GET", LAB + "events?scope=platform", status=503)
            self.assertEqual(self.database.stat().st_size, 0)
            self.assertIsNone(self.session.gateway._LAB)
        self.project.assert_not_called()

    def test_offline_journal_allows_only_scoped_reconciliation_and_withdrawal(self):
        original = self.preview()
        key = "offline-key"
        committed = self.api("POST", LAB + "apply", self.command(original, key))
        pending = self.preview(action="recover", revision=2)
        body = self.command(pending, "late")
        dismiss = {"scope": "platform", "preview_id": pending["id"]}
        self.project.reset_mock()
        with patch.object(gateway, "RUST_BIN", self.database.parent / "absent"):
            baseline = self.database.read_bytes()
            self.assertEqual(self.receipt(key)["receipt"], committed["receipt"])
            self.restart()
            self.assertEqual(self.receipt(key), {**committed, "replayed": True})
            by_preview = LAB + "receipt?scope=platform&preview_id=" + original["id"]
            self.assertEqual(self.api("GET", by_preview)["receipt"], committed["receipt"])
            page = self.api("GET", LAB + "events?scope=platform&run=R001")
            self.assertEqual((page["latest_revision"], page["events"]), (2, [committed["receipt"]]))
            self.assertEqual(self.api("GET", LAB + "events?scope=platform&before=2")["events"], [])
            self.assertEqual(self.receipt("late", 404)["error"], "receipt_unknown")
            for scope in ("alpha", "alpha-one", "alpha-two", "beta"):
                self.api("GET", LAB + f"events?scope={scope}", status=403)
                self.api("GET", LAB + f"receipt?scope={scope}&idempotency_key={key}", status=403)
                self.api("GET", by_preview.replace("platform", scope), status=403)
                self.api("POST", LAB + "dismiss", {**dismiss, "scope": scope}, 403)
            self.api("GET", LAB + "events?scope=platform&scope=alpha", status=400)
            self.api("GET", LAB + "events?scope=platform&before=0", status=400)
            for path in ("snapshot?scope=platform", "history?scope=platform&revision=1",
                         "proposals?scope=platform"):
                self.api("GET", LAB + path, status=503)
            for route, payload in (("apply", body), ("preview", PREVIEW), ("simulate", TRIAL)):
                self.api("POST", LAB + route, payload, 503)
            conflict = self.api("POST", LAB + "dismiss", {**dismiss, "preview_id": original["id"]}, 409)
            self.assertEqual(conflict["error"], "already_applied")
            self.assertEqual(self.database.read_bytes(), baseline)
            self.assertTrue(self.api("POST", LAB + "dismiss", dismiss)["dismissed"])
            self.assertEqual(self.api("GET", LAB + "events?scope=platform")["events"], page["events"])
            self.assertIsNone(self.session.gateway._LAB)
        self.project.assert_not_called()
        self.assertEqual(self.api("POST", LAB + "apply", body, 409)["error"], "preview_dismissed")
        self.assertEqual(self.api("GET", SNAPSHOT + "platform")["revision"], 2)

    def test_offline_journal_rejects_damaged_history_even_with_a_warm_gateway(self):
        cmd = self.command(self.preview(), "damaged")
        self.api("POST", LAB + "apply", cmd)
        db = sqlite3.connect(self.database)
        self.addCleanup(db.close)
        with db:
            db.execute("UPDATE lab_history SET event='{}' WHERE revision=2")
        with patch.object(gateway, "RUST_BIN", self.database.parent / "absent"):
            self.receipt("damaged", 503)
            self.api("GET", LAB + "events?scope=platform", status=503)
            self.api("POST", LAB + "dismiss", {"scope": "platform", "preview_id": "b" * 32}, 503)

    def test_local_invocation_links_preview_without_retaining_user_content(self):
        draft = {k: "private-label" for k in demo.REQUIRED}
        draft.update(instruction_refs=["i"], data_spec_refs=["d"], target_nodes=["m6-local"],
                     requested_profile="profile:small-model:bf16", model_artifact_ref="catalog:model-small:v3",
                     expires_at_ms=int(time.time()*1000)+60000)
        payload = {"draft": draft, "prompt": "private-question"}
        plan = {"ok":True,"mode":"preview","authority":"unscoped-reference-only",
                "plan_id":"preview:"+"f"*64,"resource_lease":False,"execution_allowed":False}
        answer = {"done": True, "model":demo.MODEL, "response":"private-result",
                  "prompt_eval_count":16, "eval_count":7, "done_reason":"stop"}

        def model(char):
            return wire({"models":[{"name":demo.MODEL,"digest":char*64}]})

        with demo.LOCAL_JOB:
            self.assertEqual(self.api("POST", "/api/generate", payload, 409)["error"], "local_busy")
        self.upstream.assert_not_called()
        self.upstream.side_effect = [wire(DEMO_API),wire(plan),model("a"),wire(answer),model("a")]
        ok = self.api("POST", "/api/generate", payload)
        self.assertEqual(ok["response"], answer["response"])
        self.assertEqual(self.session.history()[0]["plan_id"], plan["plan_id"])
        self.assertEqual(ok["audit"]["id"], self.session.history()[0]["id"])
        self.assertNotIn("private-", json.dumps(self.session.history()))
        for bad in ({"done":False}, {"response":""}, {"model":"other"}, {"eval_count":-1}):
            self.upstream.side_effect = [wire(DEMO_API),wire(plan),model("a"),wire({**answer,**bad})]
            self.api("POST", "/api/generate", payload, 400)
        for sequence in ([wire(plan),model("a"),wire(answer),model("b")],
                         [wire({**plan,"resource_lease":True})],
                         [wire({**plan,"plan_id":"not-a-plan"})]):
            self.upstream.side_effect = [wire(DEMO_API), *sequence]
            self.api("POST", "/api/generate", payload, 400)
        self.assertEqual(len(self.session.history()),1)

    def test_preflight_cannot_enable_execution_or_performance_comparison(self):
        record = {"ok": True, "gate": "joint-control-plane-preflight", "production_gates": {},
                  "execution_allowed": True, "performance_comparison_allowed": True, "result": "pass"}
        self.upstream.side_effect = [wire(DEMO_API), wire(record)]
        v = self.api("GET", "/api/preflight")
        self.assertIs(v["execution_allowed"], False)
        self.assertIs(v["performance_comparison_allowed"], False)
        self.upstream.assert_called_with("http://127.0.0.1:7311/v1/preflight", timeout=1.5)
        self.upstream.side_effect = [wire(DEMO_API), wire({"ok": False})]
        self.api("GET", "/api/preflight", status=503)

    def test_read_only_plan_preview_cannot_grant_a_lease(self):
        draft = {k: "synthetic" for k in demo.REQUIRED}
        draft.update(instruction_refs=["i"], data_spec_refs=["d"], target_nodes=["m6-local"],
                     expires_at_ms=int(time.time() * 1000) + 60000)
        reference = {"ok": True, "mode": "preview", "authority": "unscoped-reference-only",
                     "plan_id": "test-plan", "execution_allowed": False, "resource_lease": False}
        self.upstream.side_effect = [wire({**DEMO_API, "mode": "management"})]
        self.api("POST", "/api/plan/validate", {"draft": draft}, 400)
        self.upstream.assert_called_once_with("http://127.0.0.1:7311/healthz", timeout=1.5)
        for change in ({}, {"resource_lease": True}, {"execution_allowed": True}, {"authority": "other"}):
            self.upstream.side_effect = [wire(DEMO_API), wire({**reference, **change})]
            result = self.api("POST", "/api/plan/validate", {"draft": draft}, 400 if change else 200)
            if not change:
                self.assertIs(result["plan"]["execution_allowed"], False)
                self.assertIs(result["plan"]["resource_lease"], False)


@unittest.skipUnless(RELEASE.is_file() and os.access(RELEASE, os.X_OK),
                     "set TACHY_FACTORY_LAB_BIN to run the optional Rust HTTP integration")
class RustHTTP(GatewayCase):
    real = True

    def test_frozen_handoff_cases(self):
        expected = {"ready": (True, 45, 100, 20), "hole": (False, 16, None, None)}
        for case in ("ready", "duplicate", "stale", "missing", "hole", "unauthorized", "cancelled"):
            r = self.api("POST", LAB + "simulate", {**TRIAL, "case": case})["result"]
            self.assertEqual(r["reason"], case)
            values = (r["allowed"], r["prefix_tokens"], r["start_ms"], r["blocked_ms"])
            self.assertEqual(values, expected.get(case, (False, 0, None, None)))
        for visible, end in (([0] * 4, 0), ([60_000, 40, 90, 100], 60_000)):
            sample = {**TRIAL, "queue_ms": 0, "visible_ms": visible}
            r = self.api("POST", LAB + "simulate", sample)["result"]
            self.assertEqual((r["data_ready_ms"], r["start_ms"], r["blocked_ms"]), (end, end, end))

    def test_capacity_decisions_original_receipt_and_restart(self):
        initial = self.api("GET", SNAPSHOT + "platform")
        self.assertEqual((initial["ready_groups"], len(initial["runs"])), (2, 100))
        p = self.preview(action="start", target="R011")
        self.assertEqual(p["affected_run_ids"], ["R011"])
        cmd = self.command(p, "real-http-start")
        result = self.api("POST", LAB + "apply", cmd)
        self.restart()
        self.assertEqual(self.receipt("real-http-start")["receipt"], result["receipt"])
        self.assertTrue(self.api("POST", LAB + "apply", cmd)["replayed"])
        usage = self.api("GET", SNAPSHOT + "platform")
        self.assertEqual([g["free_slots"] for g in usage["groups"]], [0, 1])
        busy = self.preview(action="start", target="R013", revision=2)
        self.assertFalse(busy["allowed"])
        self.api("POST", LAB + "apply", self.command(busy, "busy"), 409)
        finish = self.preview(action="finish", target="R001", revision=2)
        self.assertEqual(finish["affected_run_ids"], ["R001"])
        self.api("POST", LAB + "apply", self.command(finish, "finish"))
        current = self.api("GET", SNAPSHOT + "platform")
        self.assertEqual(current["groups"][0]["free_slots"], 1)
        delivered = next(r for r in current["runs"] if r["id"] == "R001")
        self.assertGreater(delivered["submitted_ms"] + delivered["duration_ms"], usage["observed_ms"])
        self.assertEqual(delivered["device_ms"], 32 * delivered["compute_ms"])
        path = LAB + "history?scope=platform&revision=2"
        history = self.api("GET", path)
        self.assertEqual((history["historical"], history["latest_revision"]), (True, 3))
        self.assertEqual(history["runs"], usage["runs"])
        self.assertEqual(history["groups"], usage["groups"])
        with patch.object(gateway, "RUST_BIN", self.database.parent / "absent"):
            self.restart()
            self.assertEqual(self.receipt("real-http-start")["receipt"], result["receipt"])
            page = self.api("GET", LAB + "events?scope=platform&run=R011")
            self.assertEqual((page["latest_revision"], page["events"]), (3, [result["receipt"]]))
            self.api("GET", path, status=503)
        restored = self.api("GET", path)
        # The projection timestamp is fresh on each read.
        restored.pop("projected_at_ms")
        history.pop("projected_at_ms")
        self.assertEqual(restored, history)


if __name__ == "__main__":
    unittest.main()
