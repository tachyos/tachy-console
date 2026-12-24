#!/usr/bin/env bash
set -euo pipefail
umask 077
ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"
if [[ -n "${CARGO_TARGET_DIR:-}" && "$CARGO_TARGET_DIR" != /* ]]; then
  export CARGO_TARGET_DIR="$PWD/$CARGO_TARGET_DIR"
fi
cd "$ROOT"

# One owned loopback child serves the node, policy and audit matrices.
# Read Cargo's artifacts so custom target directories work without guessing.
exec python3 -I - <<'PY'
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import signal
import socket
import subprocess
import tempfile
import time

HOST = "127.0.0.1"


def require(ok, label):
    if not ok:
        raise SystemExit("FAIL " + label)


def preview_port():
    raw = os.environ.get("TACHY_CONSOLE_PREVIEW_PORT")
    if raw is not None:
        require(re.fullmatch(r"[1-9][0-9]{0,4}", raw) and "4" not in raw
                and int(raw) <= 65535, "invalid TACHY_CONSOLE_PREVIEW_PORT")
    # Some kernels allocate consecutive ports. An entire run of port-zero
    # probes may contain the forbidden digit, so sample the dynamic range.
    for _ in range(64):
        port = int(raw) if raw is not None else 50000 + secrets.randbelow(15000)
        if "4" in str(port):
            continue
        with socket.socket() as probe:
            try:
                # Like TcpListener, tolerate a prior run's TIME_WAIT, but
                # never share the port with a listener (no SO_REUSEPORT).
                probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                probe.bind((HOST, port))
                probe.listen(1)
            except OSError as error:
                if raw is None:
                    continue
                raise SystemExit(f"FAIL Console preview port unavailable ({raw}): {error}") from error
            return port
    raise SystemExit("FAIL no suitable Console preview port")


port = preview_port()
artifacts = subprocess.run(
    ["cargo", "build", "--locked", "--offline", "--message-format=json-render-diagnostics",
     "-p", "tachy-console-service", "-p", "tachyctl", "--bins"],
    check=True, stdout=subprocess.PIPE,
)
bins = {item["target"]["name"]: item["executable"]
        for item in map(json.loads, artifacts.stdout.splitlines())
        if item["reason"] == "compiler-artifact" and item.get("executable")}

# The probe is not a reservation. Only an exact post-bind message from this
# process permits the first request. A racing bind must fail without probing
# any service already listening on the port.
env = dict(os.environ, TACHY_CONSOLE_BIND=HOST, TACHY_CONSOLE_PORT=str(port))
env.pop("TACHY_CONSOLE_SYNTHETIC_SESSION_FILE", None)


def interrupt(signum, _frame):
    raise SystemExit(128 + signum)


def running():
    require(child.poll() is None, f"Console child exited on {HOST}:{port}")


def get(path):
    running()
    connection = http.client.HTTPConnection(HOST, port, timeout=3)
    try:
        connection.request("GET", path)
        response = connection.getresponse()
        require(response.status == 200, "HTTP " + path)
        data = response.read(1_048_577)
        require(len(data) <= 1_048_576, "oversized " + path)
        value = json.loads(data)
    finally:
        connection.close()
    running()
    return value


def node(command, record, reject=False):
    running()
    path = directory / "request.json"
    path.write_text(json.dumps(record), encoding="utf-8")
    result = subprocess.run(
        [bins["tachyctl"], "--url", f"http://{HOST}:{port}", "--json",
         "--body-file", str(path), "node", command],
        capture_output=True, timeout=6,
    )
    running()
    output = result.stdout + result.stderr
    require(not re.search(rb"token_proof|bootstrap_token|private_key|secret", output, re.I),
            "sensitive registration material echoed by tachyctl")
    if reject:
        require(result.returncode != 0 and b"rejected-before-state-write" in output,
                "invalid tenant was not rejected before state write")
        return
    require(result.returncode == 0, command)
    value = json.loads(result.stdout)
    require(value["ok"] is True and value["accepted"] is True
            and value["state_written"] is False and value["mtls"] == "not-connected",
            command + " response")


def matrix():
    health = get("/healthz")
    require(health["service"] == "tachy-console" and health["ok"] is True
            and health["control_only"] is True and health["port"] == port
            and health["mode"] == "demo" and health["tenant_preview"] is False, "unexpected Console identity")
    base = dict(cluster_id="local-dev", tenant_id="tenant-a", node_id="m6-local",
                node_identity="node:m6-local:key-1", node_agent_version="node-agent.v0.1",
                environment_epoch="env-local-1", capability_revision="cap:metal:v1",
                observed_at_ms=time.time_ns() // 1_000_000)
    register = dict(base, idempotency_key="idem:register:m6-local:preview",
                    request_version="tachy-node-enrollment.v0.1", token_proof="sha256:" + "a" * 64)
    heartbeat = dict(base, idempotency_key="idem:heartbeat:m6-local:preview",
                     request_version="tachy-node-heartbeat.v0.1", status="ready")
    node("register-preview", register)
    node("heartbeat-preview", heartbeat)
    node("register-preview", dict(register, tenant_id=""), reject=True)

    policy = get("/v1/nodes/preview-policy")
    require(policy["ok"] is True and policy["mode"] == "preview-policy"
            and policy["state_written"] is False and policy["mtls"] == "not-connected"
            and policy["production_registration"] == "unavailable", "node preview policy")
    audit = get("/v1/audit-events")
    meta = audit["meta"]
    events = audit["events"]
    require(audit["ok"] is True and audit["console_mode"] == "demo"
            and audit["mode"] == "reference-audit-projection"
            and meta["materialized"] is False and meta["state_written"] is False
            and meta["mtls"] == "not-connected" and isinstance(events, list) and events
            and all(event["state_written"] is False and event["authority"] == "reference-only"
                    for event in events), "audit projection")


with tempfile.TemporaryDirectory(prefix="tachy-node-preview-") as tmp:
    directory = Path(tmp)
    log = directory / "service.log"
    db = directory / "preview.db"
    subprocess.run(["python3", "-IB", "tools/demo_database.py", "--demo-db", db], check=True)
    with log.open("xb") as output:
        child = subprocess.Popen([bins["tachy-console-service"], "--demo-db", db], env=env,
                                 stdout=output, stderr=subprocess.STDOUT)
        try:
            for sig in (signal.SIGTERM, signal.SIGHUP):
                signal.signal(sig, interrupt)
            marker = f"tachy-console-service listen={HOST}:{port} mode=demo synthetic_preview=false"
            deadline = time.monotonic() + 5
            while marker not in log.read_text(encoding="utf-8").splitlines():
                running()
                require(time.monotonic() < deadline, "Console bind timeout")
                time.sleep(0.025)
            matrix()
        finally:
            if child.poll() is None:
                child.terminate()
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=3)
print("PASS node registration and heartbeat preview safety matrix")
print("PASS node preview policy and audit projection")
PY
