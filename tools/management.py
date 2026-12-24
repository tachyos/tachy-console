"""Local management Web. Trusted local files and allowlisted, read-only control checks."""
from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
import http.client
from http.server import BaseHTTPRequestHandler
import json
import os
from pathlib import Path
import re
import secrets
import threading
import time

import local_web
from management_observations import open_directory, snapshot
from management_plan import MAX_PLAN, Problem, decode, load, members, require, summary, validate

ROOT = Path(__file__).resolve().parents[1] / "ui" / "management"
ASSETS = {"/": "index.html", "/index.html": "index.html",
          "/management/style.css": "style.css", "/management/app.js": "app.js",
          "/management/views.js": "views.js", "/management/format.js": "format.js",
          "/management/setup.js": "setup.js"}
MIME = {".html": "text/html", ".js": "text/javascript", ".css": "text/css"}
for name in (
    "cell.css", "cell_members.js", "cell_common.js", "cell_instance.js", "cell_trace.js", "cell_profiles.js",
    "profile.js", "workspace.js", "navigation.js", "navigation.css", "desk.js", "desk.css", "guide.js",
    "business.js", "business_math.js", "business_ops.js", "business.css",
    "insights.js", "insights_ui.js", "insights_hardware.js", "insights_timing.js", "insights.css",
    "planning.js", "planning_logic.js", "planning.css", "measurement.js", "measurement.css",
):
    ASSETS["/management/" + name] = name
HEALTH = ((7311, "tachy-console", "/healthz"), (7312, "loom", "/v1/healthz"),
          (7313, "warp-provider", "/healthz"), (7315, "tachy-infer", "/healthz"))


def _probe(service):
    port, expected, endpoint = service
    result = dict(service=expected, port=port, state="unavailable")
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=0.5)
    try:
        conn.request("GET", endpoint, headers={"Connection": "close"})
        reply = conn.getresponse()
        if reply.status != 200:
            return result
        body = reply.read(4097)
        if len(body) > 4096:
            return result
        record = decode(body)
        if (type(record) is dict and record.get("service") == expected and record.get("port") == port
                and record.get("ok") is True and record.get("control_only") is True):
            if port == 7311 and record.get("mode") != "management":
                result["state"] = "wrong_mode"
            else:
                result["state"] = "responding"
        else:
            result["state"] = "unexpected"
    except (http.client.HTTPException, OSError, ValueError):
        pass
    finally:
        conn.close()
    return result


GATES = ("data_safety identity_and_mtls permissions tenant_isolation calculation_correctness "
         "versions ports epochs fencing idempotency_store completion rollback").split()


def _preflight():
    """A manual check. The local API owns control probes. Discard all nested payloads."""
    failure = dict(state="unavailable", execution_allowed=False)
    if _probe(HEALTH[0])["state"] != "responding":
        return failure
    conn = http.client.HTTPConnection("127.0.0.1", HEALTH[0][0], timeout=3)
    try:
        conn.request("GET", "/v1/preflight", headers={"Connection": "close"})
        reply = conn.getresponse()
        if reply.status != 200:
            return failure
        raw = reply.read(65537)
        if len(raw) > 65536:
            return failure
        value = decode(raw)
        if (type(value) is not dict or value.get("ok") is not True or value.get("mode") != "management"
                or value.get("gate") != "joint-control-plane-preflight"
                or type(value.get("production_gates")) is not dict):
            return failure
        info = value["production_gates"]
        gates = {k: info[k] if info.get(k) in ("passed", "blocked") else "unknown" for k in GATES}
        return dict(state="observed", checked_ms=time.time_ns() // 1_000_000, gates=gates, execution_allowed=False)
    except (http.client.HTTPException, OSError, ValueError):
        return failure
    finally:
        conn.close()


class Services:
    """Do not multiply probes with the number of tabs. Never cache cluster observations."""

    def __init__(self):
        self.guard = threading.Lock()
        self.expiry = 0
        self.value = []

    def current(self):
        with self.guard:
            if time.monotonic() >= self.expiry:
                with ThreadPoolExecutor(max_workers=len(HEALTH)) as group:
                    self.value = list(group.map(_probe, HEALTH))
                self.expiry = time.monotonic() + 2
            return self.value


class Registry:
    def __init__(self, cluster, observations):
        self.lock = threading.Lock()
        self.path = cluster
        self.plan = load(cluster) if cluster is not None else None
        if observations is not None:
            require(cluster is not None, "观测目录需要先指定集群清单")
            os.close(open_directory(observations))
        self.directory = observations
        self.records = None
        self.cell_history = {}

    def read(self):
        empty = dict(schema="tachy.console.management.v1", mode="management",
                     now_ms=time.time_ns() // 1_000_000, plan=None, execution_allowed=False)
        if self.path is None:
            return dict(empty, configuration="unconfigured")
        with self.lock:
            try:
                new = load(self.path)
                old = self.plan
                if ((new["cluster"], new["domain"]) != (old["cluster"], old["domain"])
                        or new["generation"] < old["generation"]
                        or (new["generation"] == old["generation"] and new != old)):
                    return dict(empty, configuration="conflict")
                history = self.cell_history.copy() if old == new else {}
                result = snapshot(new, self.directory, previous=self.records, history=history)
                # Publishing a concurrent change must not put the old view under a new plan.
                if load(self.path) != new:
                    return dict(empty, configuration="changing")
                self.plan = new
                self.cell_history = history
                if "data" in result["operations"]:
                    self.records = result["operations"]["data"]
                return result
            except (OSError, Problem):
                return dict(empty, configuration="invalid")


def status(record):
    """Small CLI response. No raw instance, model or host identifiers."""
    data = None
    if record["configuration"] == "configured":
        counts = record["observations"]["counts"]
        data = {k: record["totals"][k] for k in ("hosts", "nodev", "kvbox", "gpus", "instances")}
        data.update(generation=record["plan"]["generation"], visible_gpus=counts["visible_gpus"],
                    observed_instances=counts["observed_instances"], aggregate=counts["state"],
                    output_tps=counts["output_tps"])
    return dict(schema="tachy.console.status.v1", mode="management", configuration=record["configuration"],
                execution_allowed=False, summary=data)


def make_handler(cluster=None, observations=None):
    registry = Registry(cluster, observations)
    services = Services()
    session = secrets.token_hex(8)

    class Handler(BaseHTTPRequestHandler):
        console_mode = "management"
        server_version = "TachyConsole"
        sys_version = ""

        def log_message(self, fmt, *args):
            pass  # Private file names or query strings do not belong in request logs.

        def _send(self, status, body, media):
            self.send_response(status)
            self.send_header("Content-Type", media + "; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "private, no-store")
            if self.path == "/api/mode":
                self.send_header("X-Console-Session", session)
            self.send_header("Referrer-Policy", "no-referrer")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Cross-Origin-Resource-Policy", "same-origin")
            self.send_header("Content-Security-Policy",
                             "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; "
                             "connect-src 'self'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; "
                             "form-action 'none'")
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(body)

        def _json(self, status, value):
            self._send(status, json.dumps(value, allow_nan=False, separators=(",", ":")).encode(), "application/json")

        def _local(self):
            if not local_web.local_request(self):
                self._json(403, {"error": "local_only"})
                return False
            return True

        def do_GET(self):
            if not self._local():
                return
            if self.path == "/api/mode":
                self._json(200, {"mode": self.console_mode})
            elif self.path in ("/healthz", "/api/health"):
                self._json(200, dict(ok=True, service="tachy-console-web", mode=self.console_mode,
                                     port=self.server.server_address[1]))
            elif self.path == "/api/management/preflight":
                if self.headers.get_all("X-Console-Session", []) != [session]:
                    self._json(409, {"error": "session_changed"})
                else:
                    self._json(200, _preflight())
            elif self.path == "/api/management/status":
                self._json(200, status(registry.read()))
            elif self.path == "/api/management/snapshot":
                if self.headers.get_all("X-Console-Session", []) not in ([], [session]):
                    self._json(409, {"error": "session_changed"})
                    return
                health = services.current()
                result = registry.read()
                result["services"] = health
                self._json(200, result)
            elif self.path in ASSETS:
                asset = ROOT / ASSETS[self.path]
                try:
                    if asset.is_symlink():
                        raise FileNotFoundError
                    data = asset.read_bytes()
                except OSError:
                    self._json(404, {"error": "not_found"})
                    return
                self._send(200, data, MIME[asset.suffix])
            else:
                self._json(404, {"error": "not_found"})

        do_HEAD = do_GET

        def do_POST(self):
            if not self._local():
                return
            if self.path != "/api/management/validate":
                self._json(404, {"error": "not_found"})
                return
            if self.headers.get_all("X-Console-Session", []) != [session]:
                self._json(409, {"error": "session_changed"})
                return
            # Validation only. No upload storage, mutation, deploy or arbitrary URL fetch.
            length = self.headers.get("Content-Length", "")
            if (self.headers.get_content_type() != "application/json"
                    or len(self.headers.get_all("Content-Type", [])) != 1
                    or "Transfer-Encoding" in self.headers
                    or len(self.headers.get_all("Content-Length", [])) != 1
                    or not re.fullmatch("[1-9][0-9]{0,5}", length) or int(length) > MAX_PLAN):
                self._json(400, {"error": "invalid_upload"})
                return
            try:
                raw = self.rfile.read(int(length))
                require(len(raw) == int(length), "清单不完整")
                draft = validate(decode(raw))
                self._json(200, dict(plan=draft, totals=summary(draft), inventory=members(draft),
                                     applied=False, execution_allowed=False))
            except (OSError, Problem) as exc:
                self._json(422, dict(error="invalid_plan", message=str(exc) if isinstance(exc, Problem) else "无法读取清单"))

    return Handler
