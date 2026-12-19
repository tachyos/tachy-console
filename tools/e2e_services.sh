#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PIDS=()
cleanup() { for pid in "${PIDS[@]}"; do kill "$pid" 2>/dev/null || true; done; }
trap cleanup EXIT
start() { local name=$1 manifest=$2 package=$3 port=$4; cargo build --manifest-path "$ROOT/$manifest" -p "$package" >/dev/null; local bin="$ROOT/${manifest%%/*}/target/debug/$package"; "$bin" >/tmp/tachy-$name-service.log 2>&1 & PIDS+=("$!"); }
start infer tachy-infer/Cargo.toml tachy-infer-service 7315
start loom loom-orchestrator/Cargo.toml loom-service 7312
start warp warp-runtime/Cargo.toml warp-provider 7313
start console tachy-console/Cargo.toml tachy-console-service 7311
sleep 0.5
curl --fail --silent http://127.0.0.1:7315/healthz >/dev/null
curl --fail --silent http://127.0.0.1:7312/v1/healthz >/dev/null
curl --fail --silent http://127.0.0.1:7313/healthz >/dev/null
curl --fail --silent http://127.0.0.1:7311/healthz >/dev/null
curl --fail --silent http://127.0.0.1:7315/v1/capabilities | grep -q '"contract_gate":"tachy-contract-ref"'
curl --fail --silent http://127.0.0.1:7312/v1/capabilities | grep -q '"hard_constraints":true'
curl --fail --silent http://127.0.0.1:7313/v1/capabilities | grep -q '"execution_enabled":false'
curl --fail --silent http://127.0.0.1:7311/v1/preflight | grep -q '"performance_comparison_allowed":false'
curl --fail --silent -X POST http://127.0.0.1:7315/v1/infer-plans/validate -H 'Content-Type: application/json' --data '{"inference_plan_ref":"tachy-infer:infer-plan:plan-001@v1#sha256=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","backend_variant_ref":"tachy-infer:backend-variant:backend-001@v1#sha256=abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"}' | grep -q '"ok":true'
curl --fail --silent -X POST http://127.0.0.1:7312/v1/schedule/validate -H 'Content-Type: application/json' --data '{"inference_plan_ref":"tachy-infer:infer-plan:plan-001@v1#sha256=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","backend_variant_ref":"tachy-infer:backend-variant:backend-001@v1#sha256=abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"}' | grep -q '"ok":true'
curl --fail --silent -X POST http://127.0.0.1:7313/v1/profiles/validate -H 'Content-Type: application/json' --data '{"inference_plan_ref":"tachy-infer:infer-plan:plan-001@v1#sha256=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","backend_variant_ref":"tachy-infer:backend-variant:backend-001@v1#sha256=abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"}' | grep -q '"ok":true'
curl --fail --silent -X POST http://127.0.0.1:7311/v1/plan/preview -H 'Content-Type: application/json' --data '{"draft_id":"service-preview","tenant_id":"tenant-a","author":"operator","instruction_refs":["doc:service"],"data_spec_refs":["spec:service"],"model_artifact_ref":"artifact:model-small","target_nodes":["m6-local"],"requested_profile":"profile:small","policy_revision":"policy-1","idempotency_key":"preview-1","expires_at_ms":4102444800000}' | grep -q '"mode":"preview"'
if curl --silent --show-error -o /tmp/tachy-console-unknown-field.json -w '%{http_code}' -X POST http://127.0.0.1:7311/v1/plan/preview -H 'Content-Type: application/json' --data '{"draft_id":"service-preview","tenant_id":"tenant-a","author":"operator","instruction_refs":["doc:service"],"data_spec_refs":["spec:service"],"model_artifact_ref":"artifact:model-small","target_nodes":["m6-local"],"requested_profile":"profile:small","policy_revision":"policy-1","idempotency_key":"preview-1","expires_at_ms":4102444800000,"shell_command":"forbidden"}' | grep -q '^400$'; then
  printf '%s\n' 'PASS console rejects unknown PlanDraft fields'
else
  printf '%s\n' 'FAIL console accepted unknown PlanDraft fields' >&2
  exit 1
fi
printf '%s\n' 'PASS real Loom/Warp/TachyInfer/Console control services'
