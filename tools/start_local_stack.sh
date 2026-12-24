#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
TOOLS="$ROOT/tachy-console/tools"
mode=management
if [[ "${TACHY_DEMO_PORT:-7316}" != 7316 ]]; then
  echo "Console Web 固定使用 7316。请清除旧的 TACHY_DEMO_PORT 后重新启动。" >&2
  exit 1
fi
if [[ "${1:-}" == --demo-db ]]; then
  if [[ $# != 2 || -z "$2" || "$2" == -* ]]; then
    echo "Usage: $0 --demo-db PATH" >&2
    exit 1
  fi
  # Both the API and Web must see the same checked, initialized database.
  python3 -IB "$TOOLS/demo_database.py" "$@"
  mode=demo
else
  for arg in "$@"; do
    if [[ "$arg" == --help || "$arg" == -h ]]; then
      echo "Usage: $0 [--cluster PATH [--observations DIR] | --demo-db PATH]"
      exit 0
    fi
  done
  python3 -IB -c '
import sys
sys.path.insert(0, sys.argv[1])
import console
args = console.arguments(sys.argv[2:])
if args.stop or args.demo_db:
    raise SystemExit("Use stop_local_stack.sh to stop the stack, or --demo-db PATH for the demo.")
console.make_handler(args)
' "$TOOLS" "$@"
fi

umask 077
RUN_DIR="${TACHY_RUN_DIR:-${TMPDIR:-/tmp}/tachy-local-services}"
mkdir -p "$RUN_DIR"

# The Web process hands over 7316 after its binaries have built.
for port in 7311 7312 7313 7315; do
  if lsof -nP -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; then
    echo "port $port is already occupied" >&2
    lsof -nP -iTCP:"$port" -sTCP:LISTEN >&2
    exit 1
  fi
done

builder="$TOOLS/build_local_binary.sh"
if [[ "$mode" == management && -z "${TACHY_CELL_REPORT_BIN:-}" ]]; then
  TACHY_CELL_REPORT_BIN="$("$builder" "$TOOLS/cell-report/Cargo.toml" tachy-cell-report)"
  export TACHY_CELL_REPORT_BIN
fi
loom="$("$builder" "$ROOT/loom-orchestrator/Cargo.toml" loom-service)"
warp="$("$builder" "$ROOT/warp-runtime/Cargo.toml" warp-provider)"
infer="$("$builder" "$ROOT/tachy-infer/Cargo.toml" tachy-infer-service)"
console="$("$builder" "$ROOT/tachy-console/Cargo.toml" tachy-console-service)"

# Retain ownership of exactly the children of this launch. Use exec in the web wrapper.
pids=()
start_service() {
  local name="$1"
  shift
  "$@" >"$RUN_DIR/$name.log" 2>&1 &
  pids+=("$!")
  echo "$!" >>"$RUN_DIR/pids"
}

cleanup() {
  local pid
  for pid in ${pids[@]+"${pids[@]}"}; do
    if [[ "$(ps -o ppid= -p "$pid" 2>/dev/null | tr -d ' ')" == "$$" ]]; then
      kill "$pid" 2>/dev/null || true
    fi
  done
  if [[ -f "$RUN_DIR/owner" && "$(<"$RUN_DIR/owner")" == "$$" ]]; then
    rm -f "$RUN_DIR/owner" "$RUN_DIR/pids"
  fi
}
trap cleanup EXIT
trap 'exit 1' INT TERM
: >"$RUN_DIR/pids"
echo "$$" >"$RUN_DIR/owner"
# The stack's health checks and UI refer to these specific loopback services.
# An inherited per-binary development override must not move or expose them.
export LOOM_BIND=127.0.0.1 LOOM_PORT=7312 WARP_BIND=127.0.0.1 WARP_PORT=7313
export TACHY_INFER_BIND=127.0.0.1 TACHY_INFER_PORT=7315
export TACHY_CONSOLE_BIND=127.0.0.1 TACHY_CONSOLE_PORT=7311
start_service loom "$loom"
start_service warp "$warp"
start_service infer "$infer"
if [[ "$mode" == demo ]]; then
  start_service console "$console" "$@"
else
  start_service console "$console"
fi

wait_for_local_service() {
  local url="$1" pid
  # A successful HTTP probe alone could still be the retiring version.
  while { [[ "$url" == 7316/* ]] && ! grep -q "^Tachy Console $mode listening on " "$RUN_DIR/web.log"; } ||
      ! curl --noproxy '*' -fs --max-time 3 -o /dev/null "http://127.0.0.1:$url"; do
    for pid in "${pids[@]}"; do
      if ! kill -0 "$pid" 2>/dev/null; then
        echo "A service exited during startup. Check $RUN_DIR/." >&2
        exit 1
      fi
    done
    if (( SECONDS > deadline )); then
      echo "Local service $url did not become ready. Check $RUN_DIR/." >&2
      exit 1
    fi
    sleep 1
  done
}
deadline=$((SECONDS + 300))
for endpoint in 7311/healthz 7312/v1/healthz 7313/healthz 7315/healthz; do
  wait_for_local_service "$endpoint"
done
if [[ "$mode" == demo ]]; then
  start_service web "$TOOLS/start_factory_lab.sh" "$@"
else
  start_service web python3 -IB "$TOOLS/console.py" "$@"
fi
wait_for_local_service 7316/api/mode
if [[ "$mode" == demo ]]; then
  wait_for_local_service '7316/api/lab/snapshot?scope=platform'
fi
echo "Tachy local control stack is running ($mode)"
echo "Web UI: http://127.0.0.1:7316/"
echo "Console API: http://127.0.0.1:7311/"
echo "Loom: http://127.0.0.1:7312/"
echo "Warp: http://127.0.0.1:7313/"
echo "TachyInfer: http://127.0.0.1:7315/"
echo "Press Ctrl-C to stop the five Tachy processes."
wait
