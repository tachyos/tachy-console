#!/usr/bin/env python3
"""Local Tachy Console demonstration gateway.

This server is intentionally local-only. It demonstrates the control-plane
sequence without exposing a node shell, container socket, arbitrary URL, or
untrusted model selector. It calls only the local Ollama endpoint.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

CORE_PRINCIPLE = "数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。"
MODEL = os.environ.get("TACHY_DEMO_MODEL", "qwen2.5:0.5b")
OLLAMA = "http://127.0.0.1:11434"
ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "ui"
MAX_BODY = 32 * 1024
MAX_PROMPT = 4000
REQUIRED = (
    "draft_id", "tenant_id", "author", "instruction_refs", "data_spec_refs",
    "model_artifact_ref", "target_nodes", "requested_profile", "policy_revision",
    "idempotency_key", "expires_at_ms",
)


def json_response(handler: BaseHTTPRequestHandler, status: int, value: dict[str, Any]) -> None:
    payload = json.dumps(value, ensure_ascii=False).encode("utf-8")
    handler.send_response(status)
    handler.send_header("Content-Type", "application/json; charset=utf-8")
    handler.send_header("Content-Length", str(len(payload)))
    handler.send_header("Cache-Control", "no-store")
    handler.end_headers()
    handler.wfile.write(payload)


def read_json(handler: BaseHTTPRequestHandler) -> dict[str, Any]:
    raw_length = handler.headers.get("Content-Length", "0")
    try:
        length = int(raw_length)
    except ValueError as exc:
        raise ValueError("invalid content length") from exc
    if length <= 0 or length > MAX_BODY:
        raise ValueError("request body is empty or too large")
    value = json.loads(handler.rfile.read(length))
    if not isinstance(value, dict):
        raise ValueError("request body must be a JSON object")
    return value


def validate_draft(draft: Any) -> dict[str, Any]:
    if not isinstance(draft, dict):
        raise ValueError("draft must be a JSON object")
    missing = [key for key in REQUIRED if key not in draft]
    if missing:
        raise ValueError(f"missing fields: {', '.join(missing)}")
    unknown = sorted(set(draft) - set(REQUIRED))
    if unknown:
        raise ValueError(f"unknown fields: {', '.join(unknown)}")
    for key in REQUIRED:
        if key == "expires_at_ms":
            if not isinstance(draft[key], int) or draft[key] <= int(time.time() * 1000):
                raise ValueError("expires_at_ms must be in the future")
        elif key in ("instruction_refs", "data_spec_refs", "target_nodes"):
            if not isinstance(draft[key], list) or not draft[key] or not all(isinstance(x, str) and x for x in draft[key]):
                raise ValueError(f"{key} must be a non-empty string array")
        elif not isinstance(draft[key], str) or not draft[key]:
            raise ValueError(f"{key} must be a non-empty string")
    return draft


def ollama_get(path: str) -> dict[str, Any]:
    with urllib.request.urlopen(OLLAMA + path, timeout=5) as response:
        return json.loads(response.read())


def model_digest() -> str:
    try:
        tags = ollama_get("/api/tags")
        for item in tags.get("models", []):
            if item.get("name") == MODEL:
                return item.get("digest", "")
    except (OSError, ValueError, urllib.error.URLError):
        pass
    return ""


def generate(draft: dict[str, Any], prompt: str) -> dict[str, Any]:
    if len(prompt) > MAX_PROMPT:
        raise ValueError("prompt is too large")
    if MODEL != "qwen2.5:0.5b":
        raise ValueError("demo model is not allowlisted")
    system = (
        f"{CORE_PRINCIPLE}\n"
        "你是 Tachy 本机演示助手。只回答与当前演示任务有关的内容。"
        "不得声称已经执行节点、GPU、Docker、Podman、远程主机或生产部署。"
        "如果信息不足，明确说明。"
    )
    body = json.dumps({
        "model": MODEL,
        "system": system,
        "prompt": prompt,
        "stream": False,
        "options": {"temperature": 0, "num_predict": 160},
    }).encode("utf-8")
    request = urllib.request.Request(
        OLLAMA + "/api/generate", data=body,
        headers={"Content-Type": "application/json"}, method="POST",
    )
    started = time.perf_counter()
    with urllib.request.urlopen(request, timeout=120) as response:
        result = json.loads(response.read())
    elapsed_ms = round((time.perf_counter() - started) * 1000, 2)
    text = result.get("response", "")
    audit = {
        "audit_id": "audit:" + hashlib.sha256(f"{draft['idempotency_key']}:{text}".encode()).hexdigest()[:16],
        "tenant_id": draft["tenant_id"],
        "draft_id": draft["draft_id"],
        "model": MODEL,
        "model_digest": model_digest(),
        "output_digest": "sha256:" + hashlib.sha256(text.encode()).hexdigest(),
        "elapsed_ms": elapsed_ms,
        "principle_injected": True,
        "execution_scope": "local_ollama_only",
    }
    return {"response": text, "audit": audit}


class Handler(BaseHTTPRequestHandler):
    server_version = "TachyConsoleDemo/0.1"

    def log_message(self, fmt: str, *args: Any) -> None:
        print(f"[tachy-console-demo] {self.address_string()} {fmt % args}")

    def do_GET(self) -> None:  # noqa: N802
        if self.path == "/api/health":
            try:
                tags = ollama_get("/api/tags")
                names = [item.get("name") for item in tags.get("models", [])]
                json_response(self, 200, {"ok": MODEL in names, "model": MODEL, "models": names, "scope": "localhost"})
            except (OSError, ValueError, urllib.error.URLError) as exc:
                json_response(self, 503, {"ok": False, "model": MODEL, "error": str(exc), "scope": "localhost"})
            return
        path = "/index.html" if self.path == "/" else self.path
        if path.startswith("/") and ".." not in path:
            target = UI / path.lstrip("/")
            if target.is_file():
                content = target.read_bytes()
                content_type = "text/html; charset=utf-8" if target.suffix == ".html" else "text/plain; charset=utf-8" if target.suffix == ".js" else "text/css; charset=utf-8"
                self.send_response(200)
                self.send_header("Content-Type", content_type)
                self.send_header("Content-Length", str(len(content)))
                self.end_headers()
                self.wfile.write(content)
                return
        json_response(self, 404, {"error": "not found"})

    def do_POST(self) -> None:  # noqa: N802
        try:
            payload = read_json(self)
            if self.path == "/api/plan/validate":
                draft = validate_draft(payload.get("draft"))
                json_response(self, 200, {"ok": True, "plan": {"plan_id": f"plan:{draft['draft_id']}", "draft_id": draft["draft_id"], "policy_revision": draft["policy_revision"], "nodes": draft["target_nodes"], "scope": "local_demo"}})
                return
            if self.path == "/api/generate":
                draft = validate_draft(payload.get("draft"))
                prompt = payload.get("prompt")
                if not isinstance(prompt, str) or not prompt.strip():
                    raise ValueError("prompt is required")
                json_response(self, 200, {"ok": True, **generate(draft, prompt.strip())})
                return
            json_response(self, 404, {"error": "not found"})
        except (ValueError, json.JSONDecodeError) as exc:
            json_response(self, 400, {"ok": False, "error": str(exc)})
        except (OSError, urllib.error.URLError, TimeoutError) as exc:
            json_response(self, 502, {"ok": False, "error": f"local model unavailable: {exc}"})


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=4173)
    args = parser.parse_args()
    if args.host not in {"127.0.0.1", "localhost"}:
        raise SystemExit("demo server must bind to localhost")
    server = ThreadingHTTPServer((args.host, args.port), Handler)
    print(f"Tachy Console demo listening on http://{args.host}:{args.port}")
    server.serve_forever()


if __name__ == "__main__":
    main()
