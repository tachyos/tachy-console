#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SERVICE="${ROOT}/target/debug/tachy-console-service"
CLI="${ROOT}/target/debug/tachyctl"
PORT="${TACHY_CONSOLE_PREVIEW_PORT:-7311}"
TMP="${TMPDIR:-/tmp}/tachy-node-preview-${$}"
mkdir -p "$TMP"
cleanup() {
  if [[ -n "${PID:-}" ]]; then kill "$PID" 2>/dev/null || true; wait "$PID" 2>/dev/null || true; fi
  rm -rf "$TMP"
}
trap cleanup EXIT

cargo build --manifest-path "$ROOT/Cargo.toml" -p tachy-console-service -p tachyctl >/dev/null

cat >"$TMP/register.json" <<'JSON'
{"cluster_id":"local-dev","tenant_id":"tenant-a","node_id":"m6-local","node_identity":"node:m6-local:key-1","node_agent_version":"node-agent.v0.1","environment_epoch":"env-local-1","capability_revision":"cap:metal:v1","idempotency_key":"idem:register:m6-local:preview","token_proof":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","request_version":"tachy-node-enrollment.v0.1","observed_at_ms":1797690641000}
JSON
cat >"$TMP/heartbeat.json" <<'JSON'
{"cluster_id":"local-dev","tenant_id":"tenant-a","node_id":"m6-local","node_identity":"node:m6-local:key-1","node_agent_version":"node-agent.v0.1","environment_epoch":"env-local-1","capability_revision":"cap:metal:v1","status":"ready","idempotency_key":"idem:heartbeat:m6-local:preview","request_version":"tachy-node-heartbeat.v0.1","observed_at_ms":1797690641000}
JSON

TACHY_CONSOLE_PORT="$PORT" "$SERVICE" >"$TMP/service.log" 2>&1 &
PID=$!
sleep 0.2

"$CLI" --url "http://127.0.0.1:${PORT}" --json --body-file "$TMP/register.json" node register-preview | tee "$TMP/register.out" | grep -q '"state_written": false'
"$CLI" --url "http://127.0.0.1:${PORT}" --json --body-file "$TMP/heartbeat.json" node heartbeat-preview | tee "$TMP/heartbeat.out" | grep -q '"mtls": "not-connected"'

python3 - "$TMP/register.json" "$TMP/bad.json" <<'PY'
import json, sys
value = json.load(open(sys.argv[1]))
value["tenant_id"] = ""
json.dump(value, open(sys.argv[2], "w"))
PY
if "$CLI" --url "http://127.0.0.1:${PORT}" --json --body-file "$TMP/bad.json" node register-preview >"$TMP/bad.out" 2>&1; then
  echo "FAIL invalid tenant accepted" >&2
  exit 1
fi
grep -q 'rejected-before-state-write' "$TMP/bad.out"
if grep -Eiq 'token_proof|bootstrap_token|private_key|secret' "$TMP/register.out" "$TMP/heartbeat.out" "$TMP/bad.out"; then
  echo "FAIL sensitive registration material echoed by tachyctl" >&2
  exit 1
fi

printf '%s\n' 'PASS node registration and heartbeat preview safety matrix'
