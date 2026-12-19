#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
RUN_DIR="${TACHY_RUN_DIR:-${TMPDIR:-/tmp}/tachy-local-services}"
mkdir -p "$RUN_DIR"

for port in 7311 7312 7313 7315 7316; do
  if lsof -nP -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; then
    echo "port $port is already occupied" >&2
    lsof -nP -iTCP:"$port" -sTCP:LISTEN >&2
    exit 1
  fi
done

cargo build --manifest-path "$ROOT/loom-orchestrator/Cargo.toml" -p loom-service
cargo build --manifest-path "$ROOT/warp-runtime/Cargo.toml" -p warp-provider
cargo build --manifest-path "$ROOT/tachy-infer/Cargo.toml" -p tachy-infer-service
cargo build --manifest-path "$ROOT/tachy-console/Cargo.toml" -p tachy-console-service

start_service() {
  local name="$1"
  local binary="$2"
  "$binary" >"$RUN_DIR/$name.log" 2>&1 &
  echo "$!" >>"$RUN_DIR/pids"
}

: >"$RUN_DIR/pids"
start_service loom "$ROOT/loom-orchestrator/target/debug/loom-service"
start_service warp "$ROOT/warp-runtime/target/debug/warp-provider"
start_service infer "$ROOT/tachy-infer/target/debug/tachy-infer-service"
start_service console "$ROOT/tachy-console/target/debug/tachy-console-service"
(
  cd "$ROOT/tachy-console"
  TACHY_DEMO_PORT=7316 ./tools/start_demo.sh >"$RUN_DIR/web.log" 2>&1
) &
echo "$!" >>"$RUN_DIR/pids"

cleanup() {
  while read -r pid; do
    kill "$pid" 2>/dev/null || true
  done <"$RUN_DIR/pids"
}
trap cleanup EXIT INT TERM

sleep 2
echo "Tachy local control stack is running"
echo "Web UI: http://127.0.0.1:7316/"
echo "Console API: http://127.0.0.1:7311/"
echo "Loom: http://127.0.0.1:7312/"
echo "Warp: http://127.0.0.1:7313/"
echo "TachyInfer: http://127.0.0.1:7315/"
echo "Press Ctrl-C to stop the five Tachy processes. Ollama remains available."
wait
