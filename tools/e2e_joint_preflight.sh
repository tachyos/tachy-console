#!/usr/bin/env bash
set -euo pipefail

# Joint control-plane gate for local development. This deliberately proves that
# the services can expose contract and safety facts while refusing production
# execution. It never launches a model, GPU kernel, or data-plane workload.
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
RUN_DIR="${TMPDIR:-/tmp}/tachy-joint-preflight"
mkdir -p "$RUN_DIR"
PIDS=()
cleanup() {
  for pid in "${PIDS[@]}"; do
    kill "$pid" 2>/dev/null || true
  done
}
trap cleanup EXIT

build() {
  cargo build --manifest-path "$ROOT/$1" -p "$2" --offline >/dev/null
}
start() {
  local name=$1
  shift
  "$@" >"$RUN_DIR/$name.log" 2>&1 &
  PIDS+=("$!")
}
wait_for() {
  local url=$1
  for _ in $(seq 1 40); do
    if curl --fail --silent "$url" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.1
  done
  echo "service did not become ready: $url" >&2
  return 1
}

build tachy-control/Cargo.toml tachy-control
build tachy-infer/Cargo.toml tachy-infer-service
build loom-orchestrator/Cargo.toml loom-service
build warp-runtime/Cargo.toml warp-provider
build tachy-console/Cargo.toml tachy-console-service
build tachy-console/Cargo.toml tachyctl

start control env \
  TACHY_CONTROL_GRPC=127.0.0.1:8520 \
  TACHY_CONTROL_HTTP=127.0.0.1:8521 \
  TACHY_CONTROL_JOIN=127.0.0.1:8522 \
  TACHY_CONTROL_ENV_DIR="$ROOT/tachy-ecosystem/env" \
  "$ROOT/tachy-control/target/debug/tachy-control"
start infer "$ROOT/tachy-infer/target/debug/tachy-infer-service"
start loom "$ROOT/loom-orchestrator/target/debug/loom-service"
start warp "$ROOT/warp-runtime/target/debug/warp-provider"
start console "$ROOT/tachy-console/target/debug/tachy-console-service"

wait_for http://127.0.0.1:8521/healthz
wait_for http://127.0.0.1:7315/healthz
wait_for http://127.0.0.1:7312/v1/healthz
wait_for http://127.0.0.1:7313/healthz
wait_for http://127.0.0.1:7311/healthz

curl --fail --silent http://127.0.0.1:8521/healthz | grep -q '"service":"tachy-control"'
curl --fail --silent http://127.0.0.1:8521/healthz | grep -q '"contract_version":"tachy-control-health.v0.1"'
curl --fail --silent http://127.0.0.1:7315/v1/capabilities | grep -q '"contract_gate":"tachy-contract-ref"'
curl --fail --silent http://127.0.0.1:7315/v1/capabilities | grep -q '"environment_epoch":"local-dev"'
curl --fail --silent http://127.0.0.1:7312/v1/capabilities | grep -q '"hard_constraints":true'
curl --fail --silent http://127.0.0.1:7312/v1/capabilities | grep -q '"source_revision":"loom-service-reference-v1.8"'
curl --fail --silent http://127.0.0.1:7313/v1/capabilities | grep -q '"execution_enabled":false'
curl --fail --silent http://127.0.0.1:7313/v1/capabilities | grep -q '"contract_version":"warp-capabilities.v0.1"'

VALID_PLAN='tachy-infer:infer-plan:plan-001@v1#sha256=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef'
VALID_BACKEND='tachy-infer:backend-variant:backend-001@v1#sha256=abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789'
for endpoint in \
  http://127.0.0.1:7315/v1/infer-plans/validate \
  http://127.0.0.1:7312/v1/schedule/validate \
  http://127.0.0.1:7313/v1/profiles/validate; do
  curl --fail --silent -X POST "$endpoint" -H 'Content-Type: application/json' \
    --data "{\"inference_plan_ref\":\"$VALID_PLAN\",\"backend_variant_ref\":\"$VALID_BACKEND\"}" | grep -q '"ok":true'
done

for endpoint in \
  http://127.0.0.1:7315/v1/infer-plans/validate \
  http://127.0.0.1:7312/v1/schedule/validate \
  http://127.0.0.1:7313/v1/profiles/validate; do
  status=$(curl --silent --show-error -o "$RUN_DIR/invalid.json" -w '%{http_code}' -X POST "$endpoint" \
    -H 'Content-Type: application/json' \
    --data '{"inference_plan_ref":"plan-legacy","backend_variant_ref":"backend-legacy"}')
  test "$status" = 422
done

preflight=$(curl --fail --silent http://127.0.0.1:7311/v1/preflight)
printf '%s' "$preflight" | grep -q '"performance_comparison_allowed":false'
printf '%s' "$preflight" | grep -q '"result":"blocked"'
printf '%s' "$preflight" | grep -q '"tachy_control"'
printf '%s' "$preflight" | grep -q '"status":"ok"'

set +e
cli_output=$("$ROOT/tachy-console/target/debug/tachyctl" --url http://127.0.0.1:7311 --json verify preflight 2>&1)
cli_status=$?
set -e
test "$cli_status" -ne 0
printf '%s' "$cli_output" | grep -q '"performance_comparison_allowed": false'
printf '%s' "$cli_output" | grep -q 'preflight is blocked'

printf '%s\n' 'PASS joint Loom/Warp/TachyInfer/Control/Console contract and safety preflight'
printf '%s\n' 'PASS invalid inference references rejected with HTTP 422'
printf '%s\n' 'PASS production execution and performance comparison remain blocked by design'
