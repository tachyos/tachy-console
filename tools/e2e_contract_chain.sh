#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PIDS=()
cleanup() { for pid in "${PIDS[@]}"; do kill "$pid" 2>/dev/null || true; done; }
trap cleanup EXIT
cargo build --manifest-path "$ROOT/Cargo.toml" -p tachy-e2e-service >/dev/null
BIN="$ROOT/target/debug/tachy-e2e-service"
for pair in "infer 7315" "loom 7312" "warp 7313" "console 7311"; do read -r component port <<<"$pair"; "$BIN" "$component" "$port" >/tmp/tachy-e2e-$component.log 2>&1 & PIDS+=("$!"); done
sleep 0.5
for pair in "infer 7315" "loom 7312" "warp 7313" "console 7311"; do read -r component port <<<"$pair"; curl --fail --silent "http://127.0.0.1:$port/healthz" >/dev/null; response="$(curl --fail --silent -X POST "http://127.0.0.1:$port/validate")"; python3 - "$component" "$response" <<'PY2'
import json,sys
component,raw=sys.argv[1:]
value=json.loads(raw)
assert value["ok"],(component,value)
assert value["contract_gate"]=="shared-tachy-contract-ref"
print(f"PASS {component} shared reference gate")
PY2
done
