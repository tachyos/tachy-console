#!/usr/bin/env python3
"""Local Tachy Console demonstration gateway.

This server is intentionally local-only. It demonstrates the control-plane
sequence without exposing a node shell, container socket, arbitrary URL, or
untrusted model selector. It calls only fixed loopback services and an optional Host replay binary.
"""
from __future__ import annotations

import sys
from pathlib import Path

# Keep the historical command name. Running it without --demo-db must pass
# through the management entry point before importing any demo dependencies.
sys.path.insert(0, str(Path(__file__).resolve().parent))
if __name__ == "__main__":
    from console import main
    raise SystemExit(main())

import sqlite3
from collections import deque
import hashlib
import json
import os
import re
import secrets
import subprocess
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

import factory_gateway
import local_web
import probe_report

CORE_PRINCIPLE = "数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。"
MODEL = os.environ.get("TACHY_DEMO_MODEL", "qwen2.5:0.5b")
OLLAMA = "http://127.0.0.1:11434"
ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "ui"
MAX_BODY = 32 * 1024
MAX_PROMPT = 4000
LOCAL_JOB = threading.BoundedSemaphore(1)
ASSETS = {
    "token.js", "token_cost.js", "token_flow.js", "token.css",
    "token_business.js", "token_allocation.js", "token_billing.js", "token_business.css",
    "token_cell.js", "token_gravity.js", "token_window.js", "token_scheduling.css",
    "token_ready.js", "token_ready.css", "token_stream.js", "token_stream.css",
    "token_batch.js", "token_batch.css",
    "token_prepare.js", "token_prepare.css", "token_decision.js", "token_prepare_check.js",
    "index.html", "app.js", "common.js", "cluster.js", "tasks.js", "analysis.js",
    "local.js", "operations.js", "history.js", "factory.js", "release.js", "packages.js", "styles.css", "tenancy.html", "tenancy.js", "tenancy.css",
}


def _unique_fields(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON field")
        result[key] = value
    return result


def _not_number(_):
    raise ValueError("invalid number")


def host_memory_bytes():
    if sys.platform != "darwin":
        return None
    try:
        raw = subprocess.check_output(
            ["/usr/sbin/sysctl", "-n", "hw.memsize"], timeout=1, stderr=subprocess.DEVNULL
        )
        return int(raw)
    except (OSError, ValueError, subprocess.SubprocessError):
        return None


MEMORY_BYTES = host_memory_bytes()


class DemoSession:
    def __init__(self, database):
        self.gateway = factory_gateway.Gateway(database)
        self.store = self.gateway.activate()
        self.session_id = secrets.token_hex(8)
        self.events = deque(maxlen=100)
        self.lock = threading.Lock()

    def history(self):
        # Keep neither prompts nor outputs. A different launch starts empty.
        with self.lock:
            return list(self.events)


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


# Fixed loopback destinations only, including when a proxy is configured.
_local_open = urllib.request.build_opener(urllib.request.ProxyHandler({}), _NoRedirect()).open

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


def _strict_integer(text: str) -> int:
    # Match the unsigned JSON wire protocol before Python normalizes -0.
    if text == "-0":
        raise ValueError("non-canonical integer")
    return int(text)


def read_json(handler: BaseHTTPRequestHandler) -> dict[str, Any]:
    if (handler.headers.get_content_type() != "application/json" or
            handler.headers.get("Transfer-Encoding") or len(handler.headers.get_all("Content-Length", [])) != 1):
        raise ValueError("expected length-delimited application/json")
    raw_length = handler.headers.get("Content-Length", "0")
    try:
        length = int(raw_length)
    except ValueError as exc:
        raise ValueError("invalid content length") from exc
    if length <= 0 or length > MAX_BODY:
        raise ValueError("request body is empty or too large")
    try:
        value = json.loads(handler.rfile.read(length), object_pairs_hook=_unique_fields,
                           parse_int=_strict_integer, parse_constant=_not_number)
    except RecursionError as exc:
        raise ValueError("request nested too deeply") from exc
    if not isinstance(value, dict):
        raise ValueError("request body must be a JSON object")
    return value



def summarize_capabilities(capabilities: dict[str, Any]) -> dict[str, Any]:
    smi = str(capabilities.get("nvidia_smi") or "")
    parts = [part.strip() for part in smi.split(",")]
    gpu_model = parts[0] if parts and parts[0] else "unknown"
    memory_total = parts[1] if len(parts) > 1 and parts[1] else "unknown"
    memory_total_reported = None if memory_total.upper() in {"[N/A]", "N/A", "NONE", "NOT SUPPORTED", "UNKNOWN"} else memory_total
    driver = parts[2] if len(parts) > 2 and parts[2] else "unknown"
    nvcc = str(capabilities.get("cuda_nvcc") or "")
    release = re.search(r"release ([0-9.]+)", nvcc)
    build = re.search(r"(V[0-9.]+)", nvcc)
    cuda = "unknown"
    if release:
        cuda = release.group(1) + (f" ({build.group(1)})" if build else "")
    try:
        observed_at_ms = int(capabilities.get("observed_at_ms") or 0)
    except (TypeError, ValueError):
        observed_at_ms = 0
    system_memory_total_kib = capabilities.get("system_memory_total_kib")
    if not isinstance(system_memory_total_kib, int) or isinstance(system_memory_total_kib, bool) or system_memory_total_kib <= 0:
        system_memory_total_kib = None
    system_memory_total_gib = round(system_memory_total_kib / (1024 * 1024), 1) if system_memory_total_kib else None
    return {
        "hostname": str(capabilities.get("hostname") or "unknown"),
        "platform": str(capabilities.get("platform") or "unknown"),
        "machine": str(capabilities.get("machine") or "unknown"),
        "python": str(capabilities.get("python") or "unknown"),
        "gpu_model": gpu_model,
        "memory_total": memory_total,
        "memory_total_reported": memory_total_reported,
        "system_memory_total_kib": system_memory_total_kib,
        "system_memory_total_gib": system_memory_total_gib,
        "system_memory_source": str(capabilities.get("system_memory_source") or "unavailable"),
        "driver": driver,
        "cuda": cuda,
        "observed_at_ms": observed_at_ms,
    }


def node_memory_facts(summary: dict[str, Any]) -> dict[str, Any]:
    """Keep dedicated VRAM and OS-visible unified memory as separate facts.

    GB10 reports [N/A] for memory.total through NVML. That is an unreported
    value, not zero capacity; the OS-visible total from /proc/meminfo is the
    shared unified memory pool and must not be labeled as dedicated VRAM.
    """
    raw_total = str(summary.get("memory_total") or "unknown")
    reported = summary.get("memory_total_reported")
    gib = summary.get("system_memory_total_gib")
    has_system_memory = isinstance(gib, (int, float)) and gib > 0
    vram_text = f"显存总量 {reported}" if reported else f"显存总量未上报（驱动返回 {raw_total}）"
    unified_text = f"系统统一内存 {gib} GiB（非独立显存）" if has_system_memory else None
    combined_text = vram_text + (f" · {unified_text}" if unified_text else "")
    return {
        "vram_reported": bool(reported),
        "has_system_memory": has_system_memory,
        "gib": gib,
        "vram_text": vram_text,
        "unified_text": unified_text,
        "combined_text": combined_text,
        "source": str(summary.get("system_memory_source") or "unavailable"),
    }


def register_node(session: DemoSession, payload: dict[str, Any]) -> dict[str, Any]:
    """Demo-scoped node-initiated enrollment. Writes only the local demo registry, never a token or certificate."""
    cluster_id = payload.get("cluster_id")
    node_id = payload.get("node_id")
    token = payload.get("bootstrap_token")
    nonce = payload.get("nonce")
    capabilities = payload.get("capabilities", {})
    if not isinstance(cluster_id, str) or not cluster_id:
        raise ValueError("cluster_id and node_id are required")
    if not isinstance(node_id, str) or not node_id or len(node_id) > 128 or not all(ch.isalnum() or ch in "._-" for ch in node_id):
        raise ValueError("cluster_id and node_id are required")
    if not isinstance(token, str) or not token.startswith("tachy-bootstrap-") or len(token) < 24:
        raise ValueError("invalid or expired bootstrap token")
    if not isinstance(nonce, str) or len(nonce) < 16:
        raise ValueError("nonce must contain at least 16 characters")
    if not isinstance(capabilities, dict):
        raise ValueError("capabilities must be an object")
    summary = summarize_capabilities(capabilities)
    now_ms = int(time.time() * 1000)
    observed_at_ms = summary["observed_at_ms"] or now_ms
    with session.store.enrollment(node_id) as entry:
        sequence = entry.get("enrollment_sequence", 0) + 1
        entry.clear()
        entry.update({
            "cluster_id": cluster_id,
            "node_id": node_id,
            "node_identity": f"node:{node_id}:{summary['hostname']}",
            "node_agent_version": "tachy-node-register.v0.1",
            "environment_epoch": f"env-demo-{node_id}-{sequence}",
            "capability_revision": f"cap:{node_id}:{summary['hostname']}:{observed_at_ms}",
            "registration_mode": "demo-node-initiated",
            "registration_status": "registered",
            "registered_at_ms": now_ms,
            "enrollment_sequence": sequence,
            "nonce_digest": "sha256:" + hashlib.sha256(nonce.encode()).hexdigest()[:32],
            "capabilities": {key: capabilities.get(key) for key in ("hostname", "platform", "machine", "python", "cuda_nvcc", "nvidia_smi", "system_memory_total_kib", "system_memory_source", "observed_at_ms")},
            "summary": summary,
        })
    return {
        "ok": True,
        "accepted": True,
        "registered": True,
        "mode": "demo-node-registration",
        "state_written": True,
        "authority": "local-demo-only",
        "node_id": node_id,
        "cluster_id": cluster_id,
        "environment_epoch": entry["environment_epoch"],
        "capability_revision": entry["capability_revision"],
        "capability_summary": summary,
        "registered_at_ms": now_ms,
        "issued": False,
        "certificate": "not-issued",
        "token_stored": False,
        "mtls": "not-connected",
        "next": "demo registry records the capability snapshot only; production still requires one-time token redemption, node-generated key, CSR, mTLS certificate issuance and heartbeat",
    }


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


def plan_preview(draft: dict) -> dict:
    """Obtain a non-executable, unscoped plan reference from the Rust Console service."""
    if not demo_api(console_json("/healthz")):
        raise ValueError("请先确认 7311 也以演示模式启动。")
    body = json.dumps(draft).encode("utf-8")
    request = urllib.request.Request("http://127.0.0.1:7311/v1/plan/preview", data=body,
                                     headers={"Content-Type": "application/json"}, method="POST")
    try:
        with _local_open(request, timeout=3) as response:
            plan = json.loads(response.read(32 * 1024))
    except urllib.error.HTTPError as exc:
        raise ValueError("Console API 未接受当前草稿，请核对字段与时效。") from exc
    except (OSError, ValueError, urllib.error.URLError) as exc:
        raise ValueError("无法核对 Console API 的计划预览。") from exc
    if (not isinstance(plan, dict) or plan.get("ok") is not True
            or plan.get("execution_allowed") is not False or plan.get("resource_lease") is not False
            or plan.get("mode") != "preview" or plan.get("authority") != "unscoped-reference-only"
            or not isinstance(plan.get("plan_id"), str)):
        raise ValueError("未收到可核对的只读计划回执。")
    return {"ok": True, "plan": {"plan_id": plan["plan_id"], "draft_id": draft["draft_id"],
                                  "policy_revision": draft["policy_revision"],
                                  "nodes": draft["target_nodes"], "scope": "local_demo",
                                  "execution_allowed": False, "resource_lease": False}}


def ollama_get(path: str) -> dict[str, Any]:
    with _local_open(OLLAMA + path, timeout=5) as response:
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


def generate(session: DemoSession, draft: dict[str, Any], prompt: str) -> dict[str, Any]:
    if (draft["target_nodes"] != ["m6-local"] or
            draft["model_artifact_ref"] != "catalog:model-small:v3" or
            draft["requested_profile"] != "profile:small-model:bf16"):
        raise ValueError("本机演示只接受本机小模型模板和唯一的 m6-local 目标。")
    if len(prompt) > MAX_PROMPT:
        raise ValueError("prompt is too large")
    if MODEL != "qwen2.5:0.5b":
        raise ValueError("demo model is not allowlisted")
    plan = plan_preview(draft)["plan"]
    if not re.fullmatch(r"preview:[a-f0-9]{64}", plan["plan_id"]):
        raise ValueError("预览未提供可核对的计划编号。")
    observed = model_digest()
    if not isinstance(observed, str) or not re.fullmatch(r"(?:sha256:)?[a-f0-9]{64}", observed):
        raise ValueError("本机模型摘要不可用，未开始生成。")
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
    with _local_open(request, timeout=120) as response:
        result = json.loads(response.read(2 * 1024 * 1024))
    elapsed_ms = round((time.perf_counter() - started) * 1000, 2)
    if (not isinstance(result, dict) or result.get("done") is not True or result.get("model") != MODEL
            or not isinstance(result.get("response"), str) or not result["response"].strip()
            or any(type(result.get(k)) is not int or result[k] < 0
                   for k in ("eval_count", "prompt_eval_count"))):
        raise ValueError("未取得本机白名单模型的完整回执。")
    if model_digest() != observed:
        raise ValueError("本机模型摘要已改变，本次结果未计入已核对的调用。")
    text = result["response"]
    audit = {
        "audit_id": "audit:" + hashlib.sha256(f"{time.time_ns()}:{draft['idempotency_key']}:{text}".encode()).hexdigest()[:16],
        "tenant_id": draft["tenant_id"],
        "draft_id": draft["draft_id"],
        "model": MODEL,
        "model_digest": observed,
        "plan_id": plan["plan_id"],
        "output_digest": "sha256:" + hashlib.sha256(text.encode()).hexdigest(),
        "elapsed_ms": elapsed_ms,
        "principle_injected": True,
        "execution_scope": "local_ollama_only",
    }
    event = {
        "plan_id": plan["plan_id"], "execution_allowed": False, "resource_lease": False,
        "id": audit["audit_id"], "at_ms": int(time.time() * 1000),
        "model": MODEL, "elapsed_ms": elapsed_ms, "output_digest": audit["output_digest"],
        "output_tokens": result.get("eval_count"), "input_tokens": result.get("prompt_eval_count"),
        "model_digest": audit["model_digest"], "state": "completed",
        "done_reason": result.get("done_reason"), "quality": "unrated",
    }
    with session.lock:
        session.events.appendleft(event)
    return {"response": text, "audit": {**audit, **event}}


def console_json(path: str) -> dict[str, Any]:
    """Read a small, local-only control-plane projection from a reference service."""
    try:
        with _local_open(f"http://127.0.0.1:7311{path}", timeout=1.5) as response:
            raw = response.read(65537)
            value = json.loads(raw) if len(raw) <= 65536 else None
            if isinstance(value, dict):
                return value
    except (OSError, ValueError, urllib.error.URLError):
        pass
    return {"ok": False, "error": "demo_api_unavailable"}


def demo_api(record):
    return (record.get("mode") == "demo" and record.get("ok") is True
            and record.get("service") == "tachy-console" and record.get("port") == 7311
            and record.get("control_only") is True)


def overview(session: DemoSession) -> dict[str, Any]:
    """Assemble a safe read model. It never exposes sockets, credentials or node paths."""
    checks = {
        "console": console_json("/healthz"),
        "loom": {"ok": False, "service": "loom", "port": 7312, "state": "not_probed"},
        "warp": {"ok": False, "service": "warp-provider", "port": 7313, "state": "not_probed"},
        "infer": {"ok": False, "service": "tachy-infer", "port": 7315, "state": "not_probed"},
        "ollama": {"ok": bool(model_digest()), "service": "ollama", "scope": "localhost"},
    }
    cluster = {"ok": False, "error": "demo_api_unavailable"}
    if demo_api(checks["console"]):
        reference = console_json("/v1/cluster")
        if (reference.get("ok") is True and isinstance(reference.get("meta"), dict)
                and reference["meta"].get("authority") == "reference-only"):
            cluster = reference
    else:
        checks["console"] = {"ok": False, "service": "tachy-console", "port": 7311,
                             "state": "demo_api_unavailable"}
    enrolled = session.store.nodes()
    spark_entry = enrolled.get("spark")
    if spark_entry:
        summary = spark_entry.get("summary") or {}
        facts = node_memory_facts(summary)
        registered_at = time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(int(spark_entry.get("registered_at_ms", 0)) / 1000))
        spark_node = {
            "node_id": "spark",
            "display_name": "NVIDIA Spark",
            "state": "registered",
            "site": "演示节点",
            "device": f"NVIDIA CUDA / {summary.get('gpu_model', 'unknown')}",
            "provider": "CUDA / TensorRT（节点自主注册，待心跳）",
            "memory": f"能力快照已登记 · {facts['combined_text']} · 占用未知",
            "epoch": spark_entry.get("environment_epoch", "env-demo-spark-1"),
            "occupancy": "未知占用，禁止激活（待心跳）",
            "observed_at": f"注册快照 {registered_at}（{summary.get('cuda', 'unknown')} / 驱动 {summary.get('driver', 'unknown')}）",
        }
    else:
        spark_node = {
            "node_id": "spark",
            "display_name": "NVIDIA Spark",
            "state": "external",
            "site": "演示节点",
            "device": "NVIDIA CUDA",
            "provider": "CUDA / TensorRT（待 NodeAgent）",
            "memory": "能力快照待接入",
            "epoch": "external-unobserved",
            "occupancy": "未知占用，禁止激活",
            "observed_at": "外部节点未接入实时 Agent",
        }
    nodes = [
        {
            "node_id": "m6-local",
            "display_name": "M6 Mac Mini",
            "state": "ready" if checks["ollama"]["ok"] else "unknown",
            "site": "local",
            "device": "Apple Silicon / Metal",
            "provider": "MLX / Metal（演示投影）",
            "memory": "统一内存 · 只读快照",
            "epoch": "local-epoch-01",
            "occupancy": "local Ollama only",
            "observed_at": "本机实时读取",
        },
        spark_node,
    ]
    return {
        "ok": True,
        "scope": "localhost-read-model",
        "as_of": int(time.time() * 1000),
        "host_memory_bytes": MEMORY_BYTES,
        "process_reports": probe_report.summary(),
        "history": session.history(),
        "cluster": cluster,
        "nodes": nodes,
        "services": [
            {"id": "loom", "name": "Loom Orchestrator", "port": 7312, "state": "not_probed", "role": "调度与租约"},
            {"id": "infer", "name": "TachyInfer", "port": 7315, "state": "not_probed", "role": "推理合同与 Provider"},
            {"id": "warp", "name": "Warp Provider", "port": 7313, "state": "not_probed", "role": "Profile 与激活门"},
            {"id": "console", "name": "Console Control", "port": 7311, "state": "ready" if checks["console"].get("ok") else "degraded", "role": "控制面与审计入口"},
        ],
        "providers": [],
        "warp_capabilities": {},
        "checks": checks,
        "notice": "本机演示投影。此处不探测 Loom、Warp 或 Infer。"
                  + ("Spark 已登记演示能力快照，尚未建立心跳。" if spark_entry else "Spark 未接入 NodeAgent。"),
        "node_registry": {"path_scope": "local-demo-only", "authority": "local-demo-only", "registered_nodes": sorted(enrolled)},
    }


def catalog(session: DemoSession) -> dict[str, Any]:
    digest = model_digest()
    return {
        "ok": True,
        "models": [
            {"id": "catalog:model-small:v3", "name": "qwen2.5:0.5b", "revision": "v3", "digest": digest or None, "targets": ["M6 / Ollama"], "state": "observed" if digest else "unobserved"},
            {"id": "catalog:model-agent-small:v1", "name": "Agent Small", "revision": "v1", "digest": "待登记", "targets": ["M6", "Spark"], "state": "draft"},
        ],
        "images": [
            {"id": "runtime:native-mlx:v1", "kind": "NativePackage", "digest": "sha256:local-mlx…", "state": "reference-only"},
            {"id": "runtime:cuda-tensorrt:v1", "kind": "OCI / CUDA", "digest": "待签名", "state": "not-activated"},
        ],
        "profiles": [
            {"id": "profile:small-model:bf16", "revision": "r1", "node": "m6-local", "provider": "local-ollama-reference", "state": "preview-only"},
            {"id": "profile:spark-tensorrt:bf16", "revision": "r1", "node": "spark", "provider": "tensorrt-llm", "state": "awaiting-heartbeat" if session.store.nodes().get("spark") else "awaiting-nodeagent"},
        ],
    }


def model_sources() -> dict[str, Any]:
    """Describe allowlisted artifact registries without contacting them.

    The local demo deliberately returns a staging plan only. Production pulls
    belong to an Artifact Service that resolves immutable revisions, verifies
    manifests, signatures, SBOMs and licenses before a node ever sees bytes.
    """
    return {
        "ok": True,
        "sources": [
            {"source_id": "huggingface", "name": "Hugging Face Hub", "kind": "registry", "state": "allowlisted", "auth": "short-lived token reference", "requires_manifest": True},
            {"source_id": "modelscope", "name": "ModelScope", "kind": "registry", "state": "allowlisted", "auth": "short-lived token reference", "requires_manifest": True},
            {"source_id": "custom", "name": "用户自定义受控仓库", "kind": "registry", "state": "allowlisted", "auth": "mTLS / workload identity", "requires_manifest": True},
        ],
        "policy": {"arbitrary_url": False, "shell_command": False, "download_mode": "quarantine-then-verify", "activation": "human-or-authorized-policy"},
    }


def validate_model_pull(payload: dict[str, Any]) -> dict[str, Any]:
    source_id = payload.get("source_id")
    repo_id = payload.get("repo_id")
    revision = payload.get("revision", "main")
    targets = payload.get("target_nodes")
    if set(payload) - {"source_id", "repo_id", "revision", "target_nodes"}:
        raise ValueError("unknown model preview fields")
    if source_id not in ("huggingface", "modelscope", "custom"):
        raise ValueError("source_id must be an allowlisted registry")
    if not isinstance(repo_id, str) or not repo_id or len(repo_id) > 240:
        raise ValueError("repo_id is required")
    if any(token in repo_id for token in ("://", "..", ";", "|", "`", "$", "\\")) or any(ch.isspace() for ch in repo_id):
        raise ValueError("repo_id must be a registry identifier, not a URL or command")
    if not isinstance(revision, str) or not revision or len(revision) > 160 or any(ch.isspace() for ch in revision):
        raise ValueError("revision must be a non-empty immutable ref")
    if not isinstance(targets, list) or not targets or not all(isinstance(x, str) and x for x in targets):
        raise ValueError("target_nodes must be a non-empty string array")
    if (not re.fullmatch(r"[\w.-]+(?:/[\w.-]+)*", repo_id)
            or not re.fullmatch(r"[\w./-]+", revision) or ".." in revision
            or len(set(targets)) != len(targets) or any(t not in ("m6-local", "spark") for t in targets)):
        raise ValueError("请填写合法的制品名称、版本和已知目标。")
    return {"source_id": source_id, "repo_id": repo_id, "revision": revision, "target_nodes": targets}


def model_pull_preview(payload: dict[str, Any]) -> dict[str, Any]:
    request = validate_model_pull(payload)
    return {
        "ok": True,
        "mode": "stage-preview",
        "execution": "no-download",
        "request": request,
        "steps": [
            "resolve immutable revision",
            "fetch signed artifact manifest",
            "download into tenant-scoped quarantine",
            "verify SHA-256, signature, SBOM and license",
            "check provider and memory capability",
            "publish immutable artifact reference for approval",
        ],
        "auth": "short-lived credential reference only",
        "activation": "blocked until manifest, policy and human-or-authorized approval pass",
    }


def enrollment_preview(payload: dict[str, Any]) -> dict[str, Any]:
    cluster_id = payload.get("cluster_id")
    node_id = payload.get("node_id")
    token = payload.get("bootstrap_token")
    nonce = payload.get("nonce")
    capabilities = payload.get("capabilities", {})
    if not isinstance(cluster_id, str) or not cluster_id or not isinstance(node_id, str) or not node_id:
        raise ValueError("cluster_id and node_id are required")
    if not isinstance(token, str) or not token.startswith("tachy-bootstrap-") or len(token) < 24:
        raise ValueError("invalid or expired bootstrap token")
    if not isinstance(nonce, str) or len(nonce) < 16:
        raise ValueError("nonce must contain at least 16 characters")
    if not isinstance(capabilities, dict):
        raise ValueError("capabilities must be an object")
    return {
        "ok": True,
        "accepted": True,
        "mode": "enrollment-preview",
        "node_id": node_id,
        "cluster_id": cluster_id,
        "next": "production enrollment requires one-time token redemption, node-generated key, CSR, mTLS certificate issuance and policy approval",
        "issued": False,
        "token_stored": False,
        "capability_digest": "sha256:" + hashlib.sha256(json.dumps(capabilities, sort_keys=True).encode()).hexdigest()[:32],
    }


def runs(session: DemoSession) -> dict[str, Any]:
    return {"ok": True, "scope": "local-ollama-since-start", "runs": session.history(), "bubbles": []}


def preflight() -> dict[str, Any]:
    if not demo_api(console_json("/healthz")):
        return {"ok": False, "error": "demo_api_unavailable", "message": "请先确认 7311 也以演示模式启动。"}
    record = console_json("/v1/preflight")
    if (record.get("ok") is not True or record.get("gate") != "joint-control-plane-preflight"
            or not isinstance(record.get("production_gates"), dict)):
        return {"ok": False, "error": "preflight_unavailable", "message": "本机预检服务不可用。"}
    return {"ok": True, "as_of": int(time.time() * 1000), "scope": "localhost-read-model",
            "result": record.get("result"), "gates": record["production_gates"],
            "performance_comparison_allowed": False, "execution_allowed": False}


def placement_preview(session: DemoSession, draft: dict[str, Any]) -> dict[str, Any]:
    draft = validate_draft(draft)
    if len(draft["target_nodes"]) != 1 or draft["target_nodes"][0] not in ("m6-local", "spark"):
        return {"ok": True, "mode": "dry-run", "decision": "blocked",
                "reason": "本机预览只识别单个已登记目标。未知或混合目标不能申请资源。",
                "resource": {"reservation": False}, "evidence": ["targets:unsupported"]}
    target = draft["target_nodes"][0]
    spark = target == "spark" or target.startswith("spark-")
    if spark:
        entry = session.store.nodes().get("spark")
        if entry:
            return {
                "ok": True,
                "mode": "dry-run",
                "decision": "blocked",
                "reason": "Spark 已注册并登记能力快照，但尚未建立心跳，占用未知，不能授予资源或激活",
                "environment_epoch": entry.get("environment_epoch", "env-demo-spark-1"),
                "resource": {"memory_estimate_mb": 2048, "reservation": False},
                "evidence": ["node-capability-snapshot:registered", "node-heartbeat:missing", "external-occupancy:unknown"],
            }
        return {
            "ok": True,
            "mode": "dry-run",
            "decision": "blocked",
            "reason": "Spark 尚未接入 NodeAgent，外部占用未知，不能授予资源或激活",
            "environment_epoch": "external-unobserved",
            "resource": {"memory_estimate_mb": 2048, "reservation": False},
            "evidence": ["node-capability-snapshot:missing", "external-occupancy:unknown"],
        }
    if (draft["model_artifact_ref"] != "catalog:model-small:v3" or
            draft["requested_profile"] != "profile:small-model:bf16" or not model_digest()):
        return {"ok": True, "mode": "dry-run", "decision": "blocked",
                "reason": "缺少可核对的本机模型或模板事实。", "resource": {"reservation": False},
                "evidence": ["model:unverified"]}
    return {
        "ok": True,
        "mode": "dry-run",
        "decision": "candidate",
        "reason": "M6 本机候选，仅用于预览，不产生资源租约",
        "environment_epoch": "local-epoch-01",
        "resource": {"memory_estimate_mb": 1024, "reservation": False, "device": "Metal / unified-memory"},
        "evidence": ["local-ollama-health:ready", "warp-profile:preview-only", "loom-lease:none"],
    }


def spark_node_memory_row(entry) -> dict[str, Any]:
    if not entry:
        return {"node": "NVIDIA Spark", "device": "CUDA VRAM / unknown", "used_percent": None, "used": "unknown", "capacity": "unknown", "health": "unobserved"}
    summary = entry.get("summary") or {}
    facts = node_memory_facts(summary)
    if facts["vram_reported"]:
        capacity = str(summary.get("memory_total") or "unknown")
    elif facts["has_system_memory"]:
        capacity = f"{facts['gib']} GiB（统一内存 · 非独立显存）"
    else:
        capacity = "未上报"
    device = f"CUDA VRAM / {summary.get('gpu_model', 'unknown')}" + ("（统一内存）" if not facts["vram_reported"] and facts["has_system_memory"] else "")
    return {"node": "NVIDIA Spark", "device": device, "used_percent": None, "used": "unknown", "capacity": capacity, "health": "registered"}


def monitor(session: DemoSession) -> dict[str, Any]:
    local = session.history()
    return {
        "ok": True, "scope": "local-ollama-since-start", "as_of": int(time.time() * 1000),
        "time_range": "last-100-completions", "freshness": "process-local",
        "signals": {"goodput_tokens_per_second": None, "ttft_p95_ms": None,
                    "tpot_p95_ms": None, "requests_per_second": None,
                    "error_rate": None, "read_model_lag_ms": None},
        "series": [], "history": local,
        "services": [{"name": MODEL, "state": "observed" if model_digest() else "unknown",
                      "node": "m6-local", "ttft": None, "throughput": None}],
        "node_memory": [
            {"node": "m6-local", "device": "统一内存", "used_percent": None, "used": None,
             "capacity": f"{MEMORY_BYTES / (1 << 30):g} GiB" if MEMORY_BYTES else None,
             "health": "occupancy-unknown"},
            spark_node_memory_row(session.store.nodes().get("spark")),
        ],
    }


def spark_device_row(entry) -> dict[str, Any]:
    if not entry:
        return {"id": "spark:cuda:0", "node": "spark", "vendor": "NVIDIA", "model": "外部登记", "kind": "CUDA", "allocation": "unknown", "status": "unavailable-unknown-occupancy", "memory": "unknown", "utilization": "unknown", "temperature": "unknown", "observed_at": "NodeAgent 未连接"}
    summary = entry.get("summary") or {}
    facts = node_memory_facts(summary)
    return {"id": "spark:cuda:0", "node": "spark", "vendor": "NVIDIA", "model": summary.get("gpu_model", "外部登记"), "kind": "CUDA", "allocation": "unknown", "status": "registered-occupancy-unknown", "memory": f"已登记 · {facts['combined_text']} · 占用未知", "utilization": "unknown", "temperature": "unknown", "observed_at": "注册快照 · 待心跳"}


def resources(session: DemoSession) -> dict[str, Any]:
    entry = session.store.nodes().get("spark")
    return {
        "ok": True,
        "scope": "localhost-read-model",
        "devices": [
            {"id": "m6:unified-memory", "node": "m6-local", "vendor": "Apple", "model": "Apple Silicon",
             "kind": "Metal", "allocation": "local-demo", "status": "occupancy-unknown",
             "memory": f"{MEMORY_BYTES / (1 << 30):g} GiB" if MEMORY_BYTES else None,
             "utilization": None, "temperature": None},
            spark_device_row(entry),
        ],
        "scheduling": [
            {"node": "m6-local", "cards": "Metal / unified", "free_capacity": "可预览", "contention": "未知", "leases": None, "status": "candidate"},
            {"node": "spark", "cards": "CUDA / " + ((entry or {}).get("summary", {}).get("gpu_model", "unknown")), "free_capacity": "未知（未心跳）" if entry else "未知", "contention": "未知占用", "leases": 0, "status": "registered" if entry else "blocked"},
        ],
    }


def factories(session: DemoSession) -> dict[str, Any]:
    return {
        "ok": True,
        "factories": [
            {"id": "factory:token-local", "type": "Token Factory", "name": "Local Token Factory", "state": "demo", "services": 1, "runs": len(session.history()), "slo": "未测", "goodput": None, "risk": "unassessed", "node_scope": "m6-local"},
            {"id": "factory:agent-draft", "type": "Agent Factory", "name": "Spark Agent Factory", "state": "draft", "services": 0, "runs": 0, "slo": "待定义", "goodput": "—", "risk": "pending review", "node_scope": "spark"},
        ],
        "deployment_stages": ["draft", "validated", "staged", "canary", "active", "draining", "rolled-back"],
    }


def data_layer() -> dict[str, Any]:
    return {
        "ok": True,
        "scope": "reference-only", "synthetic": True,
        "summary": {"demands": 2, "plans": 2, "bundles": 2, "transfers": 1, "commitments": 1, "reservations": 0, "completions": 1, "violations": 0},
        "standards": [
            {"id": "DataDemand", "label": "需求", "description": "业务请求的数据身份、租户、布局和性能需求", "state": "observed"},
            {"id": "LogicalPlan", "label": "逻辑计划", "description": "与物理存储解耦的数据访问计划", "state": "observed"},
            {"id": "PlanBundle", "label": "计划包", "description": "可签名、可重放、可下发的执行计划证据", "state": "observed"},
            {"id": "TransferRequest", "label": "传输请求", "description": "带租户、纪元、布局和幂等身份的数据传输", "state": "observed"},
            {"id": "Completion", "label": "完成事实", "description": "正确性、fencing、摘要和资源结算的权威事实", "state": "authoritative"},
        ],
        "stores": [
            {"id": "store:tachy-kv-local", "name": "TachyKV", "class": "KV / cache pool", "role": "KVCache、DataObjectRef 物理映射", "protocol": "TachyKV connector", "tier": "hot / remote", "state": "reference-adapter", "authority": "Tachy Data Layer"},
            {"id": "store:tachy-fs-local", "name": "TachyFS", "class": "parallel data filesystem", "role": "模型制品、数据集和分片文件", "protocol": "TachyFS client", "tier": "durable / parallel", "state": "reference-adapter", "authority": "Tachy Data Layer"},
            {"id": "store:mooncake", "name": "Mooncake", "class": "distributed KV cache", "role": "跨节点 KVCache 池和 Prefill/Decode 传输", "protocol": "adapter contract", "tier": "remote / transport", "state": "planned-adapter", "authority": "external provider"},
            {"id": "store:lmcache", "name": "LMCache", "class": "multi-tier KV cache", "role": "GPU → CPU → NVMe / remote 的 KV 分层", "protocol": "adapter contract", "tier": "multi-tier", "state": "planned-adapter", "authority": "external provider"},
            {"id": "store:lustre", "name": "Lustre", "class": "parallel filesystem", "role": "大模型、数据集和高吞吐文件访问", "protocol": "POSIX / mount adapter", "tier": "durable / parallel", "state": "planned-adapter", "authority": "external provider"},
        ],
        "adapter_contract": {"name": "Tachy Storage Adapter", "version": "v0.1", "required": ["tenant_scope", "DataObjectRef", "layout_fingerprint", "environment_epoch", "capability_snapshot", "integrity_evidence", "performance_window", "fencing"], "forbidden": ["raw_gpu_pointer", "long_lived_secret", "unscoped_path", "unverified_completion"]},
        "demands": [
            {"id": "demand:local-demo-001", "tenant": "tenant-a", "layout": "layout:token-input:v1", "state": "completed", "commitment": "optional", "environment_epoch": "local-epoch-01"},
            {"id": "demand:agent-draft-002", "tenant": "tenant-a", "layout": "layout:agent-evidence:v1", "state": "planned", "commitment": "none", "environment_epoch": "external-unobserved"},
        ],
        "commitments": [
            {"id": "commitment:local-demo-001", "demand_id": "demand:local-demo-001", "class": "latency", "p95_ms": 35, "confidence": "sampled", "expires": "local-demo-session", "usable": True, "evidence": "evidence:ollama-local"},
        ],
        "completions": [
            {"id": "completion:local-demo-001", "demand_id": "demand:local-demo-001", "state": "accepted", "bytes": 1840, "latency_ms": 8.4, "fencing": "reference-only", "correctness": "verified"},
        ],
        "flow": [
            {"id": "demand", "label": "DataDemand", "count": 2, "description": "业务意图和约束"},
            {"id": "logical-plan", "label": "LogicalPlan", "count": 2, "description": "逻辑访问计划"},
            {"id": "plan-bundle", "label": "PlanBundle", "count": 2, "description": "签名计划包"},
            {"id": "transfer", "label": "TransferRequest", "count": 1, "description": "执行传输"},
            {"id": "completion", "label": "Completion", "count": 1, "description": "权威完成事实"},
        ],
    }


def audit(session: DemoSession) -> dict[str, Any]:
    events = [{"at_ms": row["at_ms"], "type": "ModelCompletion", "subject": row["model"],
               "result": row["state"], "actor": "local-ollama", "trace": row["id"]}
              for row in session.history()]
    return {
        "ok": True,
        "scope": "localhost-redacted-audit",
        "events": events,
        "policies": [
            {"name": "核心原则注入", "state": "enforced", "revision": "policy-17"},
            {"name": "未知占用禁止激活", "state": "enforced", "revision": "policy-17"},
            {"name": "模型不得直接执行", "state": "enforced", "revision": "policy-17"},
            {"name": "生产 Command API", "state": "pending-identity", "revision": "policy-17"},
        ],
    }


class _Handler(BaseHTTPRequestHandler):
    console_mode = "demo"
    session: DemoSession
    server_version = "TachyConsoleDemo/0.1"

    def log_message(self, fmt: str, *args: Any) -> None:
        # A lookup key may be present in the query. Do not write queries to logs.
        route = getattr(self, "path", "").partition("?")[0]
        print(f"[tachy-console-demo] {self.address_string()} {route!r}")

    def local_request(self) -> bool:
        if not local_web.local_request(self):
            json_response(self, 403, {"ok": False, "error": "loopback_only",
                                     "message": "请直接打开当前本机演示地址。"})
            return False
        # A tab from before session pinning must reload, even if its origin is
        # unchanged. Legacy CLI requests have neither browser nor session headers.
        browser = "Origin" in self.headers or any(
            key.lower().startswith("sec-fetch-") for key in self.headers)
        data = (self.path.startswith("/api/") and not self.path.startswith("/api/management/")
                and self.path not in ("/api/mode", "/api/health"))
        session = self.headers.get_all("X-Console-Session", [])
        if (session or (browser and data)) and session != [self.session.session_id]:
            json_response(self, 409, {"ok": False, "error": "session_changed"})
            return False
        return True

    def end_headers(self) -> None:
        if getattr(self, "path", None) == "/api/mode":
            self.send_header("X-Console-Session", self.session.session_id)
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Cross-Origin-Resource-Policy", "same-origin")
        self.send_header("Content-Security-Policy",
                         "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; "
                         "frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'")
        super().end_headers()

    def do_HEAD(self) -> None:  # noqa: N802
        if not self.local_request():
            return
        asset = "index.html" if self.path == "/" else self.path[1:]
        file = UI / asset
        if asset not in ASSETS or not file.is_file() or file.is_symlink():
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Length", str(file.stat().st_size))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()

    def do_GET(self) -> None:  # noqa: N802
        if not self.local_request():
            return
        if self.path == "/api/mode":
            json_response(self, 200, {"mode": self.console_mode})
            return
        try:
            self._get()
        except (ValueError, OSError, sqlite3.Error):
            json_response(self, 503, {"ok": False, "error": "demo_unavailable"})

    def _get(self):
        if self.path.startswith("/api/lab/"):
            json_response(self, *self.session.gateway.request("GET", self.path, {}))
            return
        if self.path == "/api/preflight":
            data = preflight()
            json_response(self, 200 if data["ok"] else 503, data)
            return
        if self.path in {"/api/health", "/healthz"}:
            try:
                tags = ollama_get("/api/tags")
                names = [item.get("name") for item in tags.get("models", [])]
                json_response(self, 200, {"ok": MODEL in names, "model": MODEL, "models": names, "scope": "localhost"})
            except (OSError, ValueError, urllib.error.URLError) as exc:
                json_response(self, 503, {"ok": False, "model": MODEL, "error": str(exc), "scope": "localhost"})
            return
        if self.path == "/api/overview":
            json_response(self, 200, overview(self.session))
            return
        if self.path == "/api/catalog":
            json_response(self, 200, catalog(self.session))
            return
        if self.path == "/api/model-sources":
            json_response(self, 200, model_sources())
            return
        if self.path == "/api/runs":
            json_response(self, 200, runs(self.session))
            return
        if self.path == "/api/monitor":
            json_response(self, 200, monitor(self.session))
            return
        if self.path == "/api/resources":
            json_response(self, 200, resources(self.session))
            return
        if self.path == "/api/factories":
            json_response(self, 200, factories(self.session))
            return
        if self.path == "/api/data-layer":
            json_response(self, 200, data_layer())
            return
        if self.path == "/api/audit":
            json_response(self, 200, audit(self.session))
            return
        path = "/index.html" if self.path == "/" else self.path
        if path.startswith("/") and path[1:] in ASSETS:
            target = UI / path.lstrip("/")
            if target.is_file() and not target.is_symlink():
                content = target.read_bytes()
                if path == "/index.html":
                    # Pin the browser to the launch that sent the document,
                    # even if another server takes over before the first fetch.
                    content = content.replace(b"DEMO_SESSION_KEY", self.session.session_id.encode("ascii"), 1)
                content_type = "text/html; charset=utf-8" if target.suffix == ".html" else "text/javascript; charset=utf-8" if target.suffix == ".js" else "text/css; charset=utf-8"
                self.send_response(200)
                self.send_header("Cache-Control", "no-store")
                self.send_header("Content-Type", content_type)
                self.send_header("Content-Length", str(len(content)))
                self.end_headers()
                self.wfile.write(content)
                return
        json_response(self, 404, {"error": "not found"})

    def do_POST(self) -> None:  # noqa: N802
        try:
            if not self.local_request():
                return
            if self.path.startswith("/api/management/"):
                json_response(self, 404, {"error": "not_found"})
                return
            payload = read_json(self)
            if self.path.startswith("/api/lab/"):
                json_response(self, *self.session.gateway.request("POST", self.path, payload))
                return
            if (self.path in {"/api/plan/validate", "/api/placement/preview"} and set(payload) != {"draft"}
                    or self.path == "/api/generate" and set(payload) != {"draft", "prompt"}):
                raise ValueError("unexpected request fields")
            if self.path == "/api/plan/validate":
                draft = validate_draft(payload.get("draft"))
                json_response(self, 200, plan_preview(draft))
                return
            if self.path == "/api/generate":
                draft = validate_draft(payload.get("draft"))
                prompt = payload.get("prompt")
                if not isinstance(prompt, str) or not prompt.strip():
                    raise ValueError("prompt is required")
                if not LOCAL_JOB.acquire(blocking=False):
                    json_response(self, 409, {"ok": False, "error": "local_busy",
                                              "message": "本机已有一次模型调用，请等它结束后重试。"})
                    return
                try:
                    outcome = generate(self.session, draft, prompt.strip())
                finally:
                    LOCAL_JOB.release()
                json_response(self, 200, {"ok": True, **outcome})
                return
            if self.path == "/api/placement/preview":
                json_response(self, 200, placement_preview(self.session, payload.get("draft")))
                return
            if self.path == "/api/model-pulls/preview":
                json_response(self, 200, model_pull_preview(payload))
                return
            if self.path == "/api/node/enrollment/preview":
                json_response(self, 200, enrollment_preview(payload))
                return
            if self.path == "/api/node/enrollment/register":
                json_response(self, 200, register_node(self.session, payload))
                return
            json_response(self, 404, {"error": "not found"})
        except sqlite3.Error:
            json_response(self, 503, {"ok": False, "error": "demo_unavailable"})
        except (ValueError, json.JSONDecodeError) as exc:
            json_response(self, 400, {"ok": False, "error": str(exc)})
        except (OSError, urllib.error.URLError, TimeoutError) as exc:
            json_response(self, 502, {"ok": False, "error": f"local model unavailable: {exc}"})


def make_handler(database):
    """Bind each HTTP server to its own explicitly admitted demo scope."""
    current = DemoSession(database)

    class Handler(_Handler):
        session = current

    return Handler
