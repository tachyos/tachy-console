#!/usr/bin/env python3
"""Tachy GPU node enrollment helper.

The default operation is safe and produces a redacted enrollment request. A
preview can be sent to the local Console demo with --preview. Production
enrollment must use the same request over TLS with a one-time bootstrap token,
node-generated key and mTLS certificate issuance. The bootstrap token is never
written to disk or printed.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import secrets
import socket
import ssl
import subprocess
import time
import urllib.error
import urllib.request
from pathlib import Path


def command_output(command: list[str]) -> str | None:
    try:
        return subprocess.check_output(command, text=True, stderr=subprocess.STDOUT, timeout=5).strip()
    except (OSError, subprocess.SubprocessError):
        return None


def probe() -> dict[str, object]:
    nvcc = command_output(["/usr/local/cuda/bin/nvcc", "--version"])
    nvidia_smi = command_output(["nvidia-smi", "--query-gpu=name,memory.total,driver_version", "--format=csv,noheader"])
    return {
        "hostname": socket.gethostname(),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "python": platform.python_version(),
        "cuda_nvcc": nvcc or "unavailable",
        "nvidia_smi": nvidia_smi or "unavailable",
        "observed_at_ms": int(time.time() * 1000),
    }


def safe_node_id(value: str) -> bool:
    return bool(value) and len(value) <= 128 and all(ch.isalnum() or ch in "._-" for ch in value)


def request_payload(args: argparse.Namespace) -> dict[str, object]:
    if not safe_node_id(args.node_id):
        raise SystemExit("node-id must contain only letters, digits, '.', '_' or '-'")
    if not args.bootstrap_token or not args.bootstrap_token.startswith("tachy-bootstrap-"):
        raise SystemExit("bootstrap-token must be a short-lived Console enrollment token")
    capabilities = probe()
    nonce = secrets.token_urlsafe(24)
    return {
        "cluster_id": args.cluster_id,
        "node_id": args.node_id,
        "nonce": nonce,
        "capabilities": capabilities,
        "token_proof": "sha256:" + hashlib.sha256(args.bootstrap_token.encode()).hexdigest(),
        "request_version": "tachy-node-enrollment.v0.1",
    }


def post_preview(url: str, payload: dict[str, object], token: str) -> dict[str, object]:
    if not url.startswith("https://") and not url.startswith("http://127.0.0.1"):
        raise SystemExit("network enrollment requires HTTPS. HTTP is allowed only for localhost demo preview")
    body = dict(payload)
    body["bootstrap_token"] = token
    request = urllib.request.Request(url, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"}, method="POST")
    context = ssl.create_default_context() if url.startswith("https://") else None
    try:
        with urllib.request.urlopen(request, timeout=8, context=context) as response:
            return json.loads(response.read())
    except (OSError, ValueError, urllib.error.URLError) as exc:
        raise SystemExit(f"enrollment request failed: {exc}") from exc


def main() -> None:
    parser = argparse.ArgumentParser(description="Create a safe Tachy GPU node enrollment request")
    parser.add_argument("--cluster-id")
    parser.add_argument("--node-id")
    parser.add_argument("--bootstrap-token", help="one-time token. It is never persisted")
    parser.add_argument("--output", type=Path, help="write redacted request JSON")
    parser.add_argument("--preview", metavar="CONSOLE_URL", help="send to /api/node/enrollment/preview")
    parser.add_argument("--probe", action="store_true", help="print local capability snapshot and exit")
    args = parser.parse_args()
    if args.probe:
        print(json.dumps(probe(), ensure_ascii=False, indent=2))
        return
    if not args.cluster_id or not args.node_id or not args.bootstrap_token:
        parser.error("--cluster-id, --node-id and --bootstrap-token are required unless --probe is used")
    payload = request_payload(args)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n")
        os.chmod(args.output, 0o600)
        print(f"wrote redacted enrollment request to {args.output}")
    else:
        print(json.dumps(payload, ensure_ascii=False, indent=2))
    if args.preview:
        url = args.preview.rstrip("/") + "/api/node/enrollment/preview"
        result = post_preview(url, payload, args.bootstrap_token)
        print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
