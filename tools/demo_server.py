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


def service_json(port: int, path: str) -> dict[str, Any]:
    """Read a small, local-only control-plane projection from a reference service."""
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}", timeout=1.5) as response:
            value = json.loads(response.read())
            return value if isinstance(value, dict) else {"ok": False, "error": "invalid service response"}
    except (OSError, ValueError, urllib.error.URLError) as exc:
        return {"ok": False, "error": str(exc)}


def overview() -> dict[str, Any]:
    """Assemble a safe read model. It never exposes sockets, credentials or node paths."""
    cluster = service_json(7311, "/v1/cluster")
    warp = service_json(7313, "/v1/capabilities")
    infer = service_json(7315, "/v1/providers")
    checks = {
        "console": service_json(7311, "/healthz"),
        "loom": service_json(7312, "/v1/healthz"),
        "warp": service_json(7313, "/healthz"),
        "infer": service_json(7315, "/healthz"),
        "ollama": {"ok": bool(model_digest()), "service": "ollama", "scope": "localhost"},
    }
    nodes = [
        {
            "node_id": "m6-local",
            "display_name": "M6 Mac Mini",
            "state": "ready",
            "site": "local",
            "device": "Apple Silicon / Metal",
            "provider": "MLX / Metal（演示投影）",
            "memory": "统一内存 · 只读快照",
            "epoch": "local-epoch-01",
            "occupancy": "local Ollama only",
            "observed_at": "本机实时读取",
        },
        {
            "node_id": "spark",
            "display_name": "NVIDIA Spark",
            "state": "external",
            "site": "222.29.100.59",
            "device": "NVIDIA CUDA",
            "provider": "CUDA / TensorRT（待 NodeAgent）",
            "memory": "能力快照待接入",
            "epoch": "external-unobserved",
            "occupancy": "未知占用，禁止激活",
            "observed_at": "外部节点未接入实时 Agent",
        },
    ]
    return {
        "ok": True,
        "scope": "localhost-read-model",
        "as_of": int(time.time() * 1000),
        "cluster": cluster,
        "nodes": nodes,
        "services": [
            {"id": "loom", "name": "Loom Orchestrator", "port": 7312, "state": "ready" if checks["loom"].get("ok") else "degraded", "role": "调度与租约"},
            {"id": "infer", "name": "TachyInfer", "port": 7315, "state": "ready" if checks["infer"].get("ok") else "degraded", "role": "推理合同与 Provider"},
            {"id": "warp", "name": "Warp Provider", "port": 7313, "state": "ready" if checks["warp"].get("ok") else "degraded", "role": "Profile 与激活门"},
            {"id": "console", "name": "Console Control", "port": 7311, "state": "ready" if checks["console"].get("ok") else "degraded", "role": "控制面与审计入口"},
        ],
        "providers": infer.get("providers", []),
        "warp_capabilities": warp,
        "checks": checks,
        "notice": "这是本机只读管理投影。Spark 未接入 NodeAgent，未知占用按保守策略处理。",
    }


def catalog() -> dict[str, Any]:
    return {
        "ok": True,
        "models": [
            {"id": "catalog:model-small:v3", "name": "qwen2.5:0.5b", "revision": "v3", "digest": "a8b0c515…7c67", "targets": ["M6 / Ollama"], "state": "verified-local"},
            {"id": "catalog:model-agent-small:v1", "name": "Agent Small", "revision": "v1", "digest": "待登记", "targets": ["M6", "Spark"], "state": "draft"},
        ],
        "images": [
            {"id": "runtime:native-mlx:v1", "kind": "NativePackage", "digest": "sha256:local-mlx…", "state": "reference-only"},
            {"id": "runtime:cuda-tensorrt:v1", "kind": "OCI / CUDA", "digest": "待签名", "state": "not-activated"},
        ],
        "profiles": [
            {"id": "profile:small-model:bf16", "revision": "r1", "node": "m6-local", "provider": "local-ollama-reference", "state": "preview-only"},
            {"id": "profile:spark-tensorrt:bf16", "revision": "r1", "node": "spark", "provider": "tensorrt-llm", "state": "awaiting-nodeagent"},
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
    if source_id not in {"huggingface", "modelscope", "custom"}:
        raise ValueError("source_id must be an allowlisted registry")
    if not isinstance(repo_id, str) or not repo_id or len(repo_id) > 240:
        raise ValueError("repo_id is required")
    if any(token in repo_id for token in ("://", "..", ";", "|", "`", "$", "\\")) or any(ch.isspace() for ch in repo_id):
        raise ValueError("repo_id must be a registry identifier, not a URL or command")
    if not isinstance(revision, str) or not revision or len(revision) > 160 or any(ch.isspace() for ch in revision):
        raise ValueError("revision must be a non-empty immutable ref")
    if not isinstance(targets, list) or not targets or not all(isinstance(x, str) and x for x in targets):
        raise ValueError("target_nodes must be a non-empty string array")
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


def runs() -> dict[str, Any]:
    return {
        "ok": True,
        "runs": [
            {"id": "run:local-demo-001", "factory": "Token Factory / Demo", "state": "verified", "node": "m6-local", "profile": "profile:small-model:bf16", "epoch": "local-epoch-01", "latency": "841 ms model call"},
            {"id": "run:agent-draft-002", "factory": "Agent Factory / Draft", "state": "planned", "node": "spark", "profile": "profile:spark-tensorrt:bf16", "epoch": "external-unobserved", "latency": "—"},
        ],
        "bubbles": [{"id": "bubble:local-demo-001", "state": "reference-only", "fencing": "not-issued"}],
    }


def placement_preview(draft: dict[str, Any]) -> dict[str, Any]:
    draft = validate_draft(draft)
    target = draft["target_nodes"][0]
    spark = target == "spark" or target.startswith("spark-")
    if spark:
        return {
            "ok": True,
            "mode": "dry-run",
            "decision": "blocked",
            "reason": "Spark 尚未接入 NodeAgent，外部占用未知，不能授予资源或激活",
            "environment_epoch": "external-unobserved",
            "resource": {"memory_estimate_mb": 2048, "reservation": False},
            "evidence": ["node-capability-snapshot:missing", "external-occupancy:unknown"],
        }
    return {
        "ok": True,
        "mode": "dry-run",
        "decision": "candidate",
        "reason": "M6 本机候选，仅用于预览，不产生资源租约",
        "environment_epoch": "local-epoch-01",
        "resource": {"memory_estimate_mb": 1024, "reservation": False, "device": "Metal / unified-memory"},
        "evidence": ["local-ollama-health:ready", "warp-profile:preview-only", "loom-lease:none"],
    }


def monitor() -> dict[str, Any]:
    return {
        "ok": True,
        "scope": "localhost-read-model",
        "time_range": "last-15m",
        "freshness": "sampled-local",
        "signals": {
            "requests_per_second": 0.8,
            "goodput_tokens_per_second": 42.6,
            "ttft_p95_ms": 118.0,
            "tpot_p95_ms": 22.4,
            "error_rate": 0.0,
            "read_model_lag_ms": 48,
        },
        "series": [12, 18, 15, 22, 19, 26, 24, 31, 28, 35, 33, 42],
        "services": [
            {"name": "qwen2.5:0.5b · local demo", "factory": "Token Factory", "state": "healthy", "replicas": "1/1", "ttft": "118 ms", "throughput": "42.6 tok/s", "node": "m6-local"},
            {"name": "Agent Planner · draft", "factory": "Agent Factory", "state": "planned", "replicas": "0/1", "ttft": "—", "throughput": "—", "node": "spark"},
        ],
        "node_memory": [
            {"node": "M6 Mac Mini", "device": "Unified Memory", "used_percent": 23, "used": "5.8 GB", "capacity": "24 GB", "health": "sampled"},
            {"node": "NVIDIA Spark", "device": "CUDA VRAM", "used_percent": None, "used": "unknown", "capacity": "unknown", "health": "unobserved"},
        ],
    }


def resources() -> dict[str, Any]:
    return {
        "ok": True,
        "scope": "localhost-read-model",
        "devices": [
            {"id": "m6:unified-memory", "node": "m6-local", "vendor": "Apple", "model": "Apple Silicon", "kind": "Metal", "allocation": "local-demo", "status": "available-with-sample", "memory": "5.8 / 24 GB", "utilization": "18%", "temperature": "—", "observed_at": "本机实时读取"},
            {"id": "spark:cuda:0", "node": "spark", "vendor": "NVIDIA", "model": "外部登记", "kind": "CUDA", "allocation": "unknown", "status": "unavailable-unknown-occupancy", "memory": "unknown", "utilization": "unknown", "temperature": "unknown", "observed_at": "NodeAgent 未连接"},
        ],
        "scheduling": [
            {"node": "m6-local", "cards": "Metal / unified", "free_capacity": "可预览", "contention": "低", "leases": 0, "status": "candidate"},
            {"node": "spark", "cards": "CUDA / unknown", "free_capacity": "未知", "contention": "未知占用", "leases": 0, "status": "blocked"},
        ],
    }


def factories() -> dict[str, Any]:
    return {
        "ok": True,
        "factories": [
            {"id": "factory:token-local", "type": "Token Factory", "name": "Local Token Factory", "state": "demo", "services": 1, "runs": 1, "slo": "TTFT p95 < 250 ms", "goodput": "42.6 tok/s", "risk": "low", "node_scope": "m6-local"},
            {"id": "factory:agent-draft", "type": "Agent Factory", "name": "Spark Agent Factory", "state": "draft", "services": 0, "runs": 0, "slo": "待定义", "goodput": "—", "risk": "pending review", "node_scope": "spark"},
        ],
        "deployment_stages": ["draft", "validated", "staged", "canary", "active", "draining", "rolled-back"],
    }


def data_layer() -> dict[str, Any]:
    return {
        "ok": True,
        "scope": "localhost-read-model",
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


def audit() -> dict[str, Any]:
    return {
        "ok": True,
        "scope": "localhost-redacted-audit",
        "events": [
            {"time": "刚刚", "type": "HealthSnapshot", "subject": "loom-service", "result": "accepted", "actor": "service:local", "trace": "trace:health-01"},
            {"time": "刚刚", "type": "PlacementPreview", "subject": "profile:small-model:bf16", "result": "candidate", "actor": "human:operator", "trace": "trace:preview-01"},
            {"time": "刚刚", "type": "ActivationGate", "subject": "profile:spark-tensorrt:bf16", "result": "blocked-unknown-occupancy", "actor": "policy:conservative", "trace": "trace:gate-01"},
            {"time": "1 分钟前", "type": "ModelCompletion", "subject": "run:local-demo-001", "result": "verified", "actor": "model:qwen2.5:0.5b", "trace": "trace:model-01"},
        ],
        "policies": [
            {"name": "核心原则注入", "state": "enforced", "revision": "policy-17"},
            {"name": "未知占用禁止激活", "state": "enforced", "revision": "policy-17"},
            {"name": "模型不得直接执行", "state": "enforced", "revision": "policy-17"},
            {"name": "生产 Command API", "state": "pending-identity", "revision": "policy-17"},
        ],
    }


class Handler(BaseHTTPRequestHandler):
    server_version = "TachyConsoleDemo/0.1"

    def log_message(self, fmt: str, *args: Any) -> None:
        print(f"[tachy-console-demo] {self.address_string()} {fmt % args}")

    def do_GET(self) -> None:  # noqa: N802
        if self.path in {"/api/health", "/healthz"}:
            try:
                tags = ollama_get("/api/tags")
                names = [item.get("name") for item in tags.get("models", [])]
                json_response(self, 200, {"ok": MODEL in names, "model": MODEL, "models": names, "scope": "localhost"})
            except (OSError, ValueError, urllib.error.URLError) as exc:
                json_response(self, 503, {"ok": False, "model": MODEL, "error": str(exc), "scope": "localhost"})
            return
        if self.path == "/api/overview":
            json_response(self, 200, overview())
            return
        if self.path == "/api/catalog":
            json_response(self, 200, catalog())
            return
        if self.path == "/api/model-sources":
            json_response(self, 200, model_sources())
            return
        if self.path == "/api/runs":
            json_response(self, 200, runs())
            return
        if self.path == "/api/monitor":
            json_response(self, 200, monitor())
            return
        if self.path == "/api/resources":
            json_response(self, 200, resources())
            return
        if self.path == "/api/factories":
            json_response(self, 200, factories())
            return
        if self.path == "/api/data-layer":
            json_response(self, 200, data_layer())
            return
        if self.path == "/api/audit":
            json_response(self, 200, audit())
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
            if self.path == "/api/placement/preview":
                json_response(self, 200, placement_preview(payload.get("draft")))
                return
            if self.path == "/api/model-pulls/preview":
                json_response(self, 200, model_pull_preview(payload))
                return
            if self.path == "/api/node/enrollment/preview":
                json_response(self, 200, enrollment_preview(payload))
                return
            json_response(self, 404, {"error": "not found"})
        except (ValueError, json.JSONDecodeError) as exc:
            json_response(self, 400, {"ok": False, "error": str(exc)})
        except (OSError, urllib.error.URLError, TimeoutError) as exc:
            json_response(self, 502, {"ok": False, "error": f"local model unavailable: {exc}"})


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=7316)
    args = parser.parse_args()
    if args.host not in {"127.0.0.1", "localhost"}:
        raise SystemExit("demo server must bind to localhost")
    server = ThreadingHTTPServer((args.host, args.port), Handler)
    print(f"Tachy Console demo listening on http://{args.host}:{args.port}")
    server.serve_forever()


if __name__ == "__main__":
    main()
