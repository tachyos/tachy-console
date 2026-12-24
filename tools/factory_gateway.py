"""Fixed local adapter for the synthetic factory. No client-selected executable or path."""
from __future__ import annotations

import json
import os
from pathlib import Path
import sqlite3
import subprocess
from threading import BoundedSemaphore, Lock

from demo_database import DemoDatabase, filename
from factory_lab import SOURCE, FactoryLab
import token_reports

ROOT = Path(__file__).resolve().parents[1]
LAB = ROOT.parent / "tachy-ecosystem/tests/integration/factory-console"
RUST_BIN = Path(os.environ.get("TACHY_FACTORY_LAB_BIN") or
                (LAB / "target/release/tachy-factory-console")).absolute()
CASES = ("ready", "duplicate", "stale", "missing", "hole", "unauthorized", "cancelled")
JOURNAL_ONLY = {
    ("GET", "/api/lab/receipt"),
    ("GET", "/api/lab/events"),
    ("POST", "/api/lab/dismiss"),
}
_WORKERS = BoundedSemaphore(3)


def project(value: dict) -> dict:
    """Only validated, synthetic records enter the process. No network in the adapter."""
    raw = json.dumps(value, ensure_ascii=True, allow_nan=False, separators=(",", ":")).encode()
    if len(raw) > 384 * 1024 or not _WORKERS.acquire(timeout=1):
        raise ValueError("lab busy or over budget")
    try:
        proc = subprocess.run(
            [str(RUST_BIN)], input=raw, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            cwd=ROOT, env={"LANG": "C"}, timeout=5, check=True,
        )
        if not 0 < len(proc.stdout) <= 1024 * 1024:
            raise ValueError("invalid projection size")
        result = json.loads(proc.stdout)
        if not isinstance(result, dict):
            raise ValueError("not an object")
        if "revision" in value and (result.get("source") != SOURCE
                                    or not 100 <= len(result.get("runs", [])) <= 132
                                    or len(result.get("next_work", [])) != len(result["runs"])):
            raise ValueError("incompatible projection")
        return result
    finally:
        _WORKERS.release()


def _simulate(body: dict):
    if body.get("scope") != "platform":
        return 403, {"ok": False, "error": "read_only", "message": "请在平台演练视角试算。"}
    visible = body.get("visible_ms")
    if (body.keys() != {"scope", "case", "queue_ms", "visible_ms"}
            or body["case"] not in CASES
            or type(visible) is not list or len(visible) != 4
            or any(type(t) is not int or not 0 <= t <= 60_000 for t in [body["queue_ms"], *visible])
            or (body["case"] == "cancelled" and visible[3] <= 90)):
        return 400, {"ok": False, "error": "invalid_window",
                     "message": "请输入 0 到 60000 的整数毫秒。取消样例的末片须在 90 毫秒后到达。"}
    sample = {k: body[k] for k in ("case", "queue_ms", "visible_ms")}
    report = project(sample)
    counts = ("prefix_tokens", "required_tokens", "complete_shards")
    times = ("data_ready_ms", "start_ms", "blocked_ms")
    if (report.keys() != {"reason", "allowed", *counts, *times}
            or report["reason"] != body["case"] or type(report["allowed"]) is not bool
            or any(type(report[k]) is not int or report[k] < 0 for k in counts)
            or any(report[k] is not None and (type(report[k]) is not int or not 0 <= report[k] <= 60_000)
                   for k in times)
            or report["allowed"] != (report["reason"] == "ready")
            or any((report[k] is not None) != report["allowed"] for k in times)
            or report["required_tokens"] == 0 or report["prefix_tokens"] > report["required_tokens"]
            or report["complete_shards"] > len(visible)
            or (report["allowed"] and (report["complete_shards"] != len(visible)
                                       or report["prefix_tokens"] != report["required_tokens"]))):
        raise ValueError("incompatible handoff")
    return 200, {"ok": True, "scope": "platform", "source": SOURCE, "synthetic": True,
                 "execution_allowed": False, "resource_lease": False,
                 "input": sample, "result": report}


def _offline(_value):
    raise RuntimeError("factory projection unavailable")


class Gateway:
    """One explicit exercise scope. Stateless replay never opens its journal."""

    FactoryLab = FactoryLab
    project = staticmethod(project)

    def __init__(self, path):
        self.DATABASE = filename(path)
        self._init = Lock()
        self._store = None
        self._LAB = None

    def activate(self):
        with self._init:
            if self._store is None:
                self._store = DemoDatabase(self.DATABASE)
            self._store.check()
            return self._store

    def request(self, method: str, path: str, body: dict):
        if path.startswith(token_reports.PREFIX):
            return token_reports.request(method, path, body, project, SOURCE)
        try:
            if not (RUST_BIN.is_file() and os.access(RUST_BIN, os.X_OK)):
                # Reconciliation may outlive the adapter. Verify the existing
                # journal afresh without seeding or caching an offline instance.
                if (method, path.partition("?")[0]) in JOURNAL_ONLY and self.DATABASE.is_file():
                    store = self.activate()
                    return FactoryLab(store.database, _offline, existing_only=True).handle(method, path, body)
                return 503, {"ok": False, "error": "lab_missing",
                             "message": "本机未加载演练程序。可使用 tools/start_factory_lab.sh --demo-db PATH 启动。"}
            if method == "POST" and path == "/api/lab/simulate":
                return _simulate(body)
            store = self.activate()
            with self._init:
                if self._LAB is None:
                    self._LAB = FactoryLab(store.database, project, existing_only=True)
            return self._LAB.handle(method, path, body)
        except (OSError, ValueError, RuntimeError, sqlite3.Error, subprocess.SubprocessError):
            return 503, {"ok": False, "error": "lab_unavailable",
                         "message": "暂时无法读取本机演练。已有操作请按原幂等键核对。"}
